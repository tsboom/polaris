use std::{
	collections::{BTreeMap, HashMap, HashSet},
	hash::Hash,
	path::Path,
};

use lasso2::Spur;

use super::{
	dictionary::{self, Dictionary, VARIOUS_ARTISTS},
	storage::{AlbumKey, ArtistKey, Song},
};

/// Albums by more artists than this are attributed to "Various Artists"
const MAX_ARTISTS: usize = 3;

pub fn is_various_artists(name: &str) -> bool {
	matches!(
		dictionary::sanitize(name).as_str(),
		"variousartists" | "various" | "va" | "v.a." | "v/a"
	)
}

/// Compilations often have no album artist, and would show up as one album for each artist in them.
/// Returns the album that songs with each of these titles and artists belong to.
pub fn group_albums(songs: &[Song], dictionary: &Dictionary) -> HashMap<AlbumKey, AlbumKey> {
	let mut candidates = Candidates::default();
	let mut folder_sizes = HashMap::<&Path, usize>::new();
	let mut folders = BTreeMap::<(&Path, Spur), Vec<(usize, &Song)>>::new();

	for song in songs {
		let path = Path::new(dictionary.resolve(&song.virtual_path.0));
		let folder = path.parent().unwrap_or(Path::new(""));
		*folder_sizes.entry(folder).or_default() += 1;
		if let Some(key) = song.album_key() {
			let album = key.name;
			let candidate = candidates.add(key, song);
			let songs = folders.entry((folder, album)).or_default();
			songs.push((candidate, song));
		}
	}

	let is_various = candidates
		.keys
		.iter()
		.map(|key| match key.artists.as_slice() {
			[artist] => is_various_artists(dictionary.resolve(&artist.0)),
			_ => false,
		})
		.collect::<Vec<_>>();

	// Songs next to each other
	for ((folder, _), songs) in &folders {
		let is_dedicated = songs.len() * 2 > folder_sizes[folder];
		if is_same_album(songs, is_dedicated, &is_various) {
			for (candidate, _) in songs {
				candidates.merge(songs[0].0, *candidate);
			}
		} else {
			// Copies of a song, some of them without an album artist
			candidates.merge_by(songs.iter().copied(), |song| song.title);
		}
	}

	// Another copy of a song from the album, in any folder
	candidates.merge_by(folders.values().flatten().copied(), |song| {
		match (song.album, song.title) {
			(Some(album), Some(title)) if !song.artists.is_empty() => {
				Some((album, title, song.artists.clone()))
			}
			_ => None,
		}
	});

	candidates.name_groups(&is_various, dictionary)
}

/// Expects songs from the same folder with the same album title.
/// Different albums may share a title, such as "Greatest Hits".
fn is_same_album(songs: &[(usize, &Song)], is_dedicated: bool, is_various: &[bool]) -> bool {
	let artists = songs.iter().map(|(c, _)| *c).collect::<HashSet<_>>();
	let is_compilation = artists.len() > 2 || artists.iter().any(|c| is_various[*c]);

	if is_dedicated {
		return is_compilation || !has_track_conflict(songs);
	}

	// This folder has all sorts of music in it, so be more careful
	let album_artists = songs
		.iter()
		.filter(|(c, song)| !song.album_artists.is_empty() && !is_various[*c])
		.map(|(c, _)| *c)
		.collect::<HashSet<_>>();
	is_compilation
		&& album_artists.len() < 2
		&& songs.iter().all(|(_, song)| song.track_number.is_some())
		&& !has_track_conflict(songs)
}

/// Whether different songs by different artists have the same place on the album
fn has_track_conflict(songs: &[(usize, &Song)]) -> bool {
	let mut tracks = HashMap::<_, Vec<(usize, Option<Spur>)>>::new();
	for (candidate, song) in songs {
		if song.track_number.is_none() {
			continue;
		}
		let others = tracks
			.entry((song.disc_number, song.track_number))
			.or_default();
		if others
			.iter()
			.any(|(c, title)| c != candidate && *title != song.title)
		{
			return true;
		}
		others.push((*candidate, song.title));
	}
	false
}

/// Each combination of album title and artists, and which of them are the same album
#[derive(Default)]
struct Candidates {
	keys: Vec<AlbumKey>,
	indices: HashMap<AlbumKey, usize>,
	num_songs: Vec<usize>,
	has_album_artists: Vec<bool>,
	parents: Vec<usize>,
}

impl Candidates {
	fn add(&mut self, key: AlbumKey, song: &Song) -> usize {
		let index = match self.indices.get(&key) {
			Some(index) => *index,
			None => {
				let index = self.keys.len();
				self.keys.push(key.clone());
				self.indices.insert(key, index);
				self.num_songs.push(0);
				self.has_album_artists.push(false);
				self.parents.push(index);
				index
			}
		};
		self.num_songs[index] += 1;
		self.has_album_artists[index] |= !song.album_artists.is_empty();
		index
	}

	fn find(&self, mut index: usize) -> usize {
		while self.parents[index] != index {
			index = self.parents[index];
		}
		index
	}

	fn merge(&mut self, a: usize, b: usize) {
		let (a, b) = (self.find(a), self.find(b));
		self.parents[a.max(b)] = a.min(b);
	}

	fn merge_by<'a, K: Eq + Hash>(
		&mut self,
		songs: impl Iterator<Item = (usize, &'a Song)>,
		get_key: impl Fn(&Song) -> Option<K>,
	) {
		let mut seen = HashMap::new();
		for (candidate, song) in songs {
			if let Some(key) = get_key(song) {
				self.merge(*seen.entry(key).or_insert(candidate), candidate);
			}
		}
	}

	fn name_groups(
		&self,
		is_various: &[bool],
		dictionary: &Dictionary,
	) -> HashMap<AlbumKey, AlbumKey> {
		let mut groups = HashMap::<usize, Vec<usize>>::new();
		for index in 0..self.keys.len() {
			groups.entry(self.find(index)).or_default().push(index);
		}

		let mut names = HashMap::new();
		for group in groups.values() {
			let name = self.name_group(group, is_various, dictionary);
			for index in group {
				names.insert(self.keys[*index].clone(), name.clone());
			}
		}
		names
	}

	fn name_group(
		&self,
		group: &[usize],
		is_various: &[bool],
		dictionary: &Dictionary,
	) -> AlbumKey {
		let first = &self.keys[group[0]];
		let various = dictionary
			.get_canon(VARIOUS_ARTISTS)
			.map(|name| AlbumKey {
				artists: [ArtistKey(name)].into_iter().collect(),
				name: first.name,
			})
			.unwrap_or_else(|| first.clone());

		if group.iter().any(|i| is_various[*i]) {
			return various;
		}
		if group.len() == 1 {
			return first.clone();
		}

		// The only album artist, unless it is on just a few of the songs
		let num_songs = group.iter().map(|i| self.num_songs[*i]).sum::<usize>();
		let mut with_album_artists = group.iter().filter(|i| self.has_album_artists[**i]);
		if let (Some(i), None) = (with_album_artists.next(), with_album_artists.next()) {
			if self.num_songs[*i] * 2 >= num_songs {
				return self.keys[*i].clone();
			}
		}

		let mut group = group.to_vec();
		group.sort_by(|a, b| {
			let (a_artists, b_artists) = (&self.keys[*a].artists, &self.keys[*b].artists);
			self.num_songs[*b]
				.cmp(&self.num_songs[*a])
				.then_with(|| dictionary.cmp(&a_artists[0].0, &b_artists[0].0))
				.then_with(|| a_artists.len().cmp(&b_artists.len()))
		});
		let mut artists = Vec::new();
		for artist in group.iter().flat_map(|i| self.keys[*i].artists.iter()) {
			if !artists.contains(artist) {
				artists.push(*artist);
			}
		}
		if artists.len() > MAX_ARTISTS {
			return various;
		}
		AlbumKey {
			artists: artists.into_iter().collect(),
			name: first.name,
		}
	}
}
