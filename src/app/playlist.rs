use core::clone::Clone;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use icu_collator::{
	options::{CollatorOptions, Strength},
	preferences::CollationNumericOrdering,
	Collator, CollatorPreferences,
};
use native_db::*;
use native_model::{native_model, Model};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use zip::{write::FileOptions, ZipArchive, ZipWriter};

use crate::app::{config, genres, index, ndb, Error};

#[derive(Clone)]
pub struct Manager {
	config_manager: config::Manager,
	index_manager: index::Manager,
	db: ndb::Manager,
}

#[derive(Debug)]
pub struct PlaylistHeader {
	pub name: String,
	pub owner: String,
	pub description: String,
	pub is_public: bool,
	pub created_at: Option<Duration>, // Since UNIX epoch. Unknown for playlists created before this was recorded.
	pub num_songs: usize,
	pub duration: Duration,
	pub num_songs_by_genre: HashMap<String, u32>,
}

#[derive(Debug)]
pub struct Playlist {
	pub header: PlaylistHeader,
	pub songs: Vec<PathBuf>,
}

#[derive(Debug, Default)]
struct M3UPlaylist {
	title: Option<String>,
	songs: Vec<PathBuf>,
}

pub type PlaylistModel = v3::PlaylistModel;
type PlaylistModelKey = v3::PlaylistModelKey;

pub mod v1 {

	use super::*;

	#[derive(Debug, Default, Serialize, Deserialize)]
	#[native_model(id = 1, version = 1)]
	#[native_db(primary_key(custom_id -> (&str, &str)))]
	pub struct PlaylistModel {
		#[secondary_key]
		pub owner: String,
		pub name: String,
		pub duration: Duration,
		pub num_songs_by_genre: BTreeMap<String, u32>,
		pub virtual_paths: Vec<PathBuf>,
	}

	impl PlaylistModel {
		fn custom_id(&self) -> (&str, &str) {
			(&self.owner, &self.name)
		}
	}
}

pub mod v2 {

	use super::*;

	#[derive(Debug, Default, Serialize, Deserialize)]
	#[native_model(id = 1, version = 2, from = v1::PlaylistModel)]
	#[native_db(primary_key(custom_id -> (&str, &str)))]
	pub struct PlaylistModel {
		#[secondary_key]
		pub owner: String,
		pub name: String,
		pub is_public: bool,
		pub created_at: Option<Duration>,
		pub duration: Duration,
		pub num_songs_by_genre: BTreeMap<String, u32>,
		pub virtual_paths: Vec<PathBuf>,
	}

	impl PlaylistModel {
		fn custom_id(&self) -> (&str, &str) {
			(&self.owner, &self.name)
		}
	}

	impl From<v1::PlaylistModel> for PlaylistModel {
		fn from(p: v1::PlaylistModel) -> Self {
			Self {
				owner: p.owner,
				name: p.name,
				is_public: false,
				created_at: None,
				duration: p.duration,
				num_songs_by_genre: p.num_songs_by_genre,
				virtual_paths: p.virtual_paths,
			}
		}
	}

	impl From<PlaylistModel> for v1::PlaylistModel {
		fn from(p: PlaylistModel) -> Self {
			Self {
				owner: p.owner,
				name: p.name,
				duration: p.duration,
				num_songs_by_genre: p.num_songs_by_genre,
				virtual_paths: p.virtual_paths,
			}
		}
	}
}

pub mod v3 {

	use super::*;

	#[derive(Debug, Default, Serialize, Deserialize)]
	#[native_model(id = 1, version = 3, from = v2::PlaylistModel)]
	#[native_db(primary_key(custom_id -> (&str, &str)))]
	pub struct PlaylistModel {
		#[secondary_key]
		pub owner: String,
		pub name: String,
		pub description: String,
		pub is_public: bool,
		pub created_at: Option<Duration>,
		pub duration: Duration,
		pub num_songs_by_genre: BTreeMap<String, u32>,
		pub virtual_paths: Vec<PathBuf>,
	}

	impl PlaylistModel {
		fn custom_id(&self) -> (&str, &str) {
			(&self.owner, &self.name)
		}
	}

	impl From<v2::PlaylistModel> for PlaylistModel {
		fn from(p: v2::PlaylistModel) -> Self {
			Self {
				owner: p.owner,
				name: p.name,
				description: String::new(),
				is_public: p.is_public,
				created_at: p.created_at,
				duration: p.duration,
				num_songs_by_genre: p.num_songs_by_genre,
				virtual_paths: p.virtual_paths,
			}
		}
	}

	impl From<PlaylistModel> for v2::PlaylistModel {
		fn from(p: PlaylistModel) -> Self {
			Self {
				owner: p.owner,
				name: p.name,
				is_public: p.is_public,
				created_at: p.created_at,
				duration: p.duration,
				num_songs_by_genre: p.num_songs_by_genre,
				virtual_paths: p.virtual_paths,
			}
		}
	}
}

impl From<PlaylistModel> for PlaylistHeader {
	fn from(p: PlaylistModel) -> Self {
		// Older playlists were saved with several genres in one name
		let num_songs = p.virtual_paths.len();
		let mut num_songs_by_genre = HashMap::<String, u32>::new();
		for (name, count) in &p.num_songs_by_genre {
			for genre in genres::clean(&[name]) {
				let total = num_songs_by_genre.entry(genre).or_default();
				*total = (*total + count).min(num_songs as u32);
			}
		}

		Self {
			name: p.name,
			owner: p.owner,
			description: p.description,
			is_public: p.is_public,
			created_at: p.created_at,
			num_songs,
			duration: p.duration,
			num_songs_by_genre,
		}
	}
}

impl From<PlaylistModel> for Playlist {
	fn from(p: PlaylistModel) -> Self {
		Self {
			songs: p.virtual_paths.clone(),
			header: p.into(),
		}
	}
}

fn count_genres(songs: &[index::Song]) -> HashMap<String, u32> {
	let mut num_songs_by_genre = HashMap::new();
	for genre in songs.iter().flat_map(|s| &s.genres) {
		*num_songs_by_genre.entry(genre.clone()).or_default() += 1;
	}
	num_songs_by_genre
}

impl Manager {
	pub fn new(
		config_manager: config::Manager,
		index_manager: index::Manager,
		db: ndb::Manager,
	) -> Self {
		Self {
			config_manager,
			index_manager,
			db,
		}
	}

	pub async fn list_playlists(&self, owner: &str) -> Result<Vec<PlaylistHeader>, Error> {
		let playlists = spawn_blocking({
			let manager = self.clone();
			let owner = owner.to_owned();
			move || {
				let transaction = manager.db.r_transaction()?;
				let playlists = transaction
					.scan()
					.secondary::<PlaylistModel>(PlaylistModelKey::owner)?
					.range(owner.as_str()..=owner.as_str())?
					.filter_map(|p| p.ok())
					.map(Playlist::from)
					.collect::<Vec<_>>();
				Ok(playlists)
			}
		})
		.await?
		.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
		Ok(self.make_headers(playlists).await)
	}

	async fn make_headers(&self, playlists: Vec<Playlist>) -> Vec<PlaylistHeader> {
		let mut headers = Vec::with_capacity(playlists.len());
		for playlist in playlists {
			headers.push(self.update_genres(playlist).await.header);
		}
		sort_playlists(&mut headers);
		headers
	}

	/// Genres of songs can change after a playlist was saved
	async fn update_genres(&self, mut playlist: Playlist) -> Playlist {
		let songs = self
			.index_manager
			.get_songs(playlist.songs.clone())
			.await
			.into_iter()
			.filter_map(|s| s.ok())
			.collect::<Vec<_>>();
		// Songs may be missing while the collection is being scanned
		if !songs.is_empty() && songs.len() == playlist.songs.len() {
			playlist.header.num_songs_by_genre = count_genres(&songs);
		}
		playlist
	}

	/// Lists playlists which users have chosen to share with everyone
	pub async fn list_public_playlists(&self) -> Result<Vec<PlaylistHeader>, Error> {
		// Playlists outlive the user who made them
		let users = self
			.config_manager
			.get_users()
			.await
			.into_iter()
			.map(|u| u.name)
			.collect::<HashSet<_>>();

		let playlists = spawn_blocking({
			let manager = self.clone();
			move || {
				let transaction = manager.db.r_transaction()?;
				let playlists = transaction
					.scan()
					.primary::<PlaylistModel>()?
					.all()?
					.filter_map(|p| p.ok())
					.filter(|p| p.is_public && users.contains(&p.owner))
					.map(Playlist::from)
					.collect::<Vec<_>>();
				Ok(playlists)
			}
		})
		.await?
		.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
		Ok(self.make_headers(playlists).await)
	}

	/// When `is_public` is not specified, existing playlists keep their visibility and new ones are private.
	/// When `description` is not specified, existing playlists keep their description and new ones have none.
	pub async fn save_playlist(
		&self,
		name: &str,
		owner: &str,
		virtual_paths: Vec<PathBuf>,
		is_public: Option<bool>,
		description: Option<String>,
	) -> Result<(), Error> {
		let songs = self
			.index_manager
			.get_songs(virtual_paths)
			.await
			.into_iter()
			.filter_map(|s| s.ok())
			.collect::<Vec<_>>();

		spawn_blocking({
			let manager = self.clone();
			let owner = owner.to_owned();
			let name = name.to_owned();
			move || {
				let transaction = manager.db.rw_transaction()?;

				let duration = songs
					.iter()
					.filter_map(|s| s.duration.map(|d| d as u64))
					.sum();

				let num_songs_by_genre = count_genres(&songs).into_iter().collect();

				let virtual_paths = songs.into_iter().map(|s| s.virtual_path).collect();

				let existing = transaction
					.get()
					.primary::<PlaylistModel>((owner.as_str(), name.as_str()))?;
				let (was_public, old_description, created_at) = match existing {
					Some(p) => (p.is_public, p.description, p.created_at),
					None => (
						false,
						String::new(),
						SystemTime::now().duration_since(UNIX_EPOCH).ok(),
					),
				};

				transaction.upsert::<PlaylistModel>(PlaylistModel {
					owner: owner.to_owned(),
					name: name.to_owned(),
					description: description.unwrap_or(old_description),
					is_public: is_public.unwrap_or(was_public),
					created_at,
					duration: Duration::from_secs(duration),
					num_songs_by_genre,
					virtual_paths,
				})?;

				transaction.commit()?;

				Ok(())
			}
		})
		.await?
		.map_err(|e| Error::NativeDatabase(Box::new(e)))
	}

	pub async fn set_playlist_visibility(
		&self,
		name: &str,
		owner: &str,
		is_public: bool,
	) -> Result<(), Error> {
		self.update_playlist(name, owner, move |p| p.is_public = is_public)
			.await
	}

	pub async fn set_playlist_description(
		&self,
		name: &str,
		owner: &str,
		description: String,
	) -> Result<(), Error> {
		self.update_playlist(name, owner, move |p| p.description = description)
			.await
	}

	async fn update_playlist<F>(&self, name: &str, owner: &str, update: F) -> Result<(), Error>
	where
		F: FnOnce(&mut PlaylistModel) + Send + 'static,
	{
		spawn_blocking({
			let manager = self.clone();
			let owner = owner.to_owned();
			let name = name.to_owned();
			move || {
				let db_error = |e| Error::NativeDatabase(Box::new(e));
				let transaction = manager.db.rw_transaction().map_err(db_error)?;
				let mut playlist = transaction
					.get()
					.primary::<PlaylistModel>((owner.as_str(), name.as_str()))
					.map_err(db_error)?
					.ok_or(Error::PlaylistNotFound)?;
				update(&mut playlist);
				transaction
					.upsert::<PlaylistModel>(playlist)
					.map_err(db_error)?;
				transaction.commit().map_err(db_error)
			}
		})
		.await?
	}

	/// Private playlists are reported as not found, so that their existence isn't revealed.
	pub async fn read_public_playlist(&self, name: &str, owner: &str) -> Result<Playlist, Error> {
		self.config_manager
			.get_user(owner)
			.await
			.map_err(|_| Error::PlaylistNotFound)?;
		let playlist = self.read_playlist(name, owner).await?;
		if !playlist.header.is_public {
			return Err(Error::PlaylistNotFound);
		}
		Ok(playlist)
	}

	pub async fn read_playlist(&self, name: &str, owner: &str) -> Result<Playlist, Error> {
		let playlist = spawn_blocking({
			let manager = self.clone();
			let owner = owner.to_owned();
			let name = name.to_owned();
			move || {
				let transaction = manager
					.db
					.r_transaction()
					.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
				match transaction.get().primary::<PlaylistModel>((owner, name)) {
					Ok(Some(p)) => Ok(Playlist::from(p)),
					Ok(None) => Err(Error::PlaylistNotFound),
					Err(e) => Err(Error::NativeDatabase(Box::new(e))),
				}
			}
		})
		.await??;
		Ok(self.update_genres(playlist).await)
	}

	pub async fn delete_playlist(&self, name: &str, owner: &str) -> Result<(), Error> {
		spawn_blocking({
			let manager = self.clone();
			let owner = owner.to_owned();
			let name = name.to_owned();
			move || {
				let transaction = manager
					.db
					.rw_transaction()
					.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
				let playlist = match transaction
					.get()
					.primary::<PlaylistModel>((owner.as_str(), name.as_str()))
				{
					Ok(Some(p)) => Ok(p),
					Ok(None) => Err(Error::PlaylistNotFound),
					Err(e) => Err(Error::NativeDatabase(Box::new(e))),
				}?;
				transaction
					.remove::<PlaylistModel>(playlist)
					.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
				transaction
					.commit()
					.map_err(|e| Error::NativeDatabase(Box::new(e)))?;
				Ok(())
			}
		})
		.await?
	}

	pub async fn export_playlist(&self, name: &str, owner: &str) -> Result<Vec<u8>, Error> {
		let playlist = self.read_playlist(name, owner).await?;

		let mut m3u = String::with_capacity(playlist.songs.len() * 128);
		m3u.push_str(&format!("#PLAYLIST:{name}\n"));

		let real_paths = self
			.config_manager
			.resolve_virtual_paths(&playlist.songs)
			.await
			.into_iter()
			.collect::<Result<Vec<_>, _>>()?;

		for song in real_paths {
			m3u.push_str(&song.to_string_lossy());
			m3u.push('\n');
		}

		Ok(m3u.into_bytes())
	}

	pub async fn export_playlists(&self, owner: &str) -> Result<Vec<u8>, Error> {
		let playlists = self.list_playlists(owner).await?;

		let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
		for header in playlists {
			let name = &header.name;
			let exported = self.export_playlist(name, owner).await?;
			zip.start_file(format!("{owner}-{name}.m3u8"), FileOptions::DEFAULT)
				.or(Err(Error::PlaylistExportZip))?;
			zip.write_all(&exported).or(Err(Error::PlaylistExportZip))?;
		}

		let zipped = zip
			.finish_into_readable()
			.or(Err(Error::PlaylistExportZip))?;
		Ok(zipped.into_inner().into_inner())
	}

	pub async fn import_playlists(
		&self,
		owner: &str,
		files: HashMap<String, Vec<u8>>,
	) -> Result<(), Error> {
		let m3us = files
			.into_iter()
			.flat_map(|(name, data)| {
				if data.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
					read_zipped_playlists(&data)
				} else {
					match String::from_utf8(data)
						.map_err(|_| Error::InvalidPlaylistTextEncoding(name.to_owned()))
					{
						Ok(data) => vec![Ok((name.to_owned(), data))],
						Err(e) => vec![Err(e)],
					}
				}
			})
			.collect::<Result<HashMap<String, String>, Error>>()?;

		for (filename, data) in m3us {
			let playlist = parse_m3u(&data);
			let title = playlist.title.unwrap_or(filename.to_owned());
			let virtual_paths = self
				.config_manager
				.virtualize_paths(&playlist.songs)
				.await
				.into_iter()
				.collect::<Result<Vec<_>, _>>()?;
			self.save_playlist(&title, owner, virtual_paths, None, None)
				.await?;
		}

		Ok(())
	}
}

fn sort_playlists(playlists: &mut [PlaylistHeader]) {
	let collator_options = {
		let mut o = CollatorOptions::default();
		o.strength = Some(Strength::Secondary);
		o
	};

	let collator_preferences = {
		let mut p = CollatorPreferences::default();
		p.numeric_ordering = Some(CollationNumericOrdering::True);
		p
	};

	let collator = Collator::try_new(collator_preferences, collator_options).unwrap();

	playlists.sort_by(|a, b| collator.compare(&a.name, &b.name));
}

fn parse_m3u(data: &str) -> M3UPlaylist {
	let mut playlist = M3UPlaylist::default();

	for line in data.split_terminator('\n') {
		if line.starts_with("#PLAYLIST:") {
			if let Some((_, title)) = line.split_once(":") {
				playlist.title = Some(title.to_owned());
			}
		} else if line.starts_with("#") {
			continue;
		} else {
			playlist.songs.push(PathBuf::from_str(line).unwrap());
		}
	}

	playlist
}

fn read_zipped_playlists(data: &Vec<u8>) -> Vec<Result<(String, String), Error>> {
	let Ok(mut zip) = ZipArchive::new(Cursor::new(data)) else {
		return vec![Err(Error::PlaylistImportZip)];
	};

	(0..zip.len())
		.map(|i| {
			zip.by_index(i)
				.map_err(|_| Error::PlaylistImportZip)
				.and_then(|mut file| {
					let filename = file.name().to_owned();
					let mut content = String::new();
					file.read_to_string(&mut content)
						.map_err(|_| Error::InvalidPlaylistTextEncoding(filename.clone()))?;
					Ok((filename, content))
				})
		})
		.collect()
}

#[cfg(test)]
mod test {
	use std::collections::HashMap;
	use std::path::PathBuf;

	use std::time::Duration;

	use crate::app::playlist::{v1, v2, PlaylistModel};
	use crate::app::test::{self, Context};
	use crate::app::{ndb, Error};
	use crate::test_name;

	const TEST_USER: &str = "test_user";
	const TEST_PASSWORD: &str = "password";
	const TEST_PLAYLIST_NAME: &str = "Chill & Grill";
	const TEST_MOUNT_NAME: &str = "root";

	async fn list_all_songs(ctx: &Context) -> Vec<PathBuf> {
		let paths = ctx
			.index_manager
			.flatten(PathBuf::from(TEST_MOUNT_NAME))
			.await
			.unwrap()
			.into_iter()
			.collect::<Vec<_>>();

		assert_eq!(paths.len(), 13);
		paths
	}

	#[tokio::test]
	async fn save_playlist_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), None, None)
			.await
			.unwrap();

		let found_playlists = ctx
			.playlist_manager
			.list_playlists(TEST_USER)
			.await
			.unwrap();

		assert_eq!(found_playlists.len(), 1);
		assert_eq!(found_playlists[0].name.as_str(), TEST_PLAYLIST_NAME);
	}

	#[tokio::test]
	async fn save_playlist_is_idempotent() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.mount(TEST_MOUNT_NAME, "test-data/small-collection")
			.build()
			.await;

		ctx.scanner.run_scan().await.unwrap();

		let songs = list_all_songs(&ctx).await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, songs.clone(), None, None)
			.await
			.unwrap();

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, songs.clone(), None, None)
			.await
			.unwrap();

		let playlist = ctx
			.playlist_manager
			.read_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.unwrap();
		assert_eq!(playlist.songs.len(), 13);
	}

	#[tokio::test]
	async fn delete_playlist_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.mount(TEST_MOUNT_NAME, "test-data/small-collection")
			.build()
			.await;

		ctx.scanner.run_scan().await.unwrap();
		let songs = list_all_songs(&ctx).await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, songs, None, None)
			.await
			.unwrap();

		ctx.playlist_manager
			.delete_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.unwrap();

		let found_playlists = ctx
			.playlist_manager
			.list_playlists(TEST_USER)
			.await
			.unwrap();
		assert_eq!(found_playlists.len(), 0);
	}

	#[tokio::test]
	async fn read_playlist_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.mount(TEST_MOUNT_NAME, "test-data/small-collection")
			.build()
			.await;

		ctx.scanner.run_scan().await.unwrap();

		let songs = list_all_songs(&ctx).await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, songs, None, None)
			.await
			.unwrap();

		let playlist = ctx
			.playlist_manager
			.read_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.unwrap();

		assert_eq!(playlist.songs.len(), 13);

		let first_song_path: PathBuf = [
			TEST_MOUNT_NAME,
			"Khemmis",
			"Hunted",
			"01 - Above The Water.mp3",
		]
		.iter()
		.collect();
		assert_eq!(playlist.songs[0], first_song_path);
	}

	#[tokio::test]
	async fn playlists_are_sorted_alphabetically() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.mount(TEST_MOUNT_NAME, "test-data/small-collection")
			.build()
			.await;

		for name in ["ax", "b", "Ay", "B", "àz"] {
			ctx.playlist_manager
				.save_playlist(name, TEST_USER, Vec::new(), None, None)
				.await
				.unwrap();
		}

		let playlists = ctx
			.playlist_manager
			.list_playlists(TEST_USER)
			.await
			.unwrap();

		let names = playlists
			.into_iter()
			.map(|p| p.name.to_string())
			.collect::<Vec<_>>();

		assert_eq!(names, vec!["ax", "Ay", "àz", "B", "b"]);
	}

	#[tokio::test]
	async fn export_import_playlist_zip() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.mount(TEST_MOUNT_NAME, "test-data/small-collection")
			.build()
			.await;

		ctx.scanner.run_scan().await.unwrap();

		let songs = list_all_songs(&ctx).await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, songs, None, None)
			.await
			.unwrap();

		let zip_data = ctx
			.playlist_manager
			.export_playlists(TEST_USER)
			.await
			.unwrap();

		ctx.playlist_manager
			.delete_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.unwrap();

		let playlists = ctx.playlist_manager.list_playlists(TEST_USER).await;
		assert!(playlists.unwrap().is_empty());

		let payload = HashMap::from_iter([("archive.zip".to_owned(), zip_data)]);
		ctx.playlist_manager
			.import_playlists(TEST_USER, payload)
			.await
			.unwrap();

		let playlist = ctx
			.playlist_manager
			.read_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.unwrap();

		assert_eq!(playlist.songs.len(), 13);

		let first_song_path: PathBuf = [
			TEST_MOUNT_NAME,
			"Khemmis",
			"Hunted",
			"01 - Above The Water.mp3",
		]
		.iter()
		.collect();
		assert_eq!(playlist.songs[0], first_song_path);
	}

	#[tokio::test]
	async fn playlists_are_private_by_default() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;

		ctx.playlist_manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), None, None)
			.await
			.unwrap();

		let public = ctx.playlist_manager.list_public_playlists().await.unwrap();
		assert!(public.is_empty());

		let result = ctx
			.playlist_manager
			.read_public_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await;
		assert!(matches!(result, Err(Error::PlaylistNotFound)));
	}

	#[tokio::test]
	async fn can_toggle_visibility() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;
		let manager = &ctx.playlist_manager;

		manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), Some(true), None)
			.await
			.unwrap();
		let public = manager.list_public_playlists().await.unwrap();
		assert_eq!(public.len(), 1);
		assert_eq!(public[0].name, TEST_PLAYLIST_NAME);
		assert_eq!(public[0].owner, TEST_USER);
		assert!(manager
			.read_public_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await
			.is_ok());

		manager
			.set_playlist_visibility(TEST_PLAYLIST_NAME, TEST_USER, false)
			.await
			.unwrap();
		assert!(manager.list_public_playlists().await.unwrap().is_empty());
		assert_eq!(manager.list_playlists(TEST_USER).await.unwrap().len(), 1);

		let missing = manager
			.set_playlist_visibility("missing", TEST_USER, true)
			.await;
		assert!(matches!(missing, Err(Error::PlaylistNotFound)));
	}

	#[tokio::test]
	async fn overwriting_preserves_creation_date_and_visibility() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;
		let manager = &ctx.playlist_manager;

		manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), Some(true), None)
			.await
			.unwrap();
		let before = manager.list_playlists(TEST_USER).await.unwrap();
		assert!(before[0].created_at.is_some());

		tokio::time::sleep(Duration::from_millis(5)).await;
		manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), None, None)
			.await
			.unwrap();
		let after = manager.list_playlists(TEST_USER).await.unwrap();
		assert_eq!(after.len(), 1);
		assert_eq!(after[0].created_at, before[0].created_at);
		assert!(after[0].is_public);
	}

	#[tokio::test]
	async fn playlists_from_deleted_users_are_not_public() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;
		let manager = &ctx.playlist_manager;

		manager
			.save_playlist(TEST_PLAYLIST_NAME, TEST_USER, Vec::new(), Some(true), None)
			.await
			.unwrap();
		ctx.config_manager.delete_user(TEST_USER).await.unwrap();

		assert!(manager.list_public_playlists().await.unwrap().is_empty());
		let result = manager
			.read_public_playlist(TEST_PLAYLIST_NAME, TEST_USER)
			.await;
		assert!(matches!(result, Err(Error::PlaylistNotFound)));
	}

	#[test]
	fn migrates_v1_playlists() {
		let directory = PathBuf::from_iter(["test-output", "migrates_v1_playlists"]);
		if directory.is_dir() {
			std::fs::remove_dir_all(&directory).unwrap();
		}
		std::fs::create_dir_all(&directory).unwrap();

		// Database as written by Polaris 0.16
		{
			let mut models = native_db::Models::new();
			models.define::<v1::PlaylistModel>().unwrap();
			let database = native_db::Builder::new()
				.create(&models, directory.join("polaris.ndb"))
				.unwrap();
			let transaction = database.rw_transaction().unwrap();
			for owner in ["alice", "bob"] {
				transaction
					.insert(v1::PlaylistModel {
						owner: owner.to_owned(),
						name: TEST_PLAYLIST_NAME.to_owned(),
						duration: Duration::from_secs(42),
						num_songs_by_genre: [("Jazz".to_owned(), 2)].into(),
						virtual_paths: vec!["a.mp3".into(), "b.mp3".into()],
					})
					.unwrap();
			}
			transaction.commit().unwrap();
		}

		// Migration must also succeed when there is nothing left to migrate
		for _ in 0..2 {
			let database = ndb::Manager::new(&directory).unwrap();
			let transaction = database.r_transaction().unwrap();
			let playlists = transaction
				.scan()
				.primary::<PlaylistModel>()
				.unwrap()
				.all()
				.unwrap()
				.map(|p| p.unwrap())
				.collect::<Vec<_>>();
			assert_eq!(playlists.len(), 2);
			for playlist in playlists {
				assert_eq!(playlist.name, TEST_PLAYLIST_NAME);
				assert_eq!(playlist.duration, Duration::from_secs(42));
				assert_eq!(playlist.num_songs_by_genre["Jazz"], 2);
				assert_eq!(playlist.virtual_paths.len(), 2);
				assert_eq!(playlist.created_at, None);
				assert!(!playlist.is_public);
				assert!(playlist.description.is_empty());
			}
		}
	}

	#[test]
	fn migrates_v2_playlists() {
		let directory = PathBuf::from_iter(["test-output", "migrates_v2_playlists"]);
		if directory.is_dir() {
			std::fs::remove_dir_all(&directory).unwrap();
		}
		std::fs::create_dir_all(&directory).unwrap();

		{
			let mut models = native_db::Models::new();
			models.define::<v1::PlaylistModel>().unwrap();
			models.define::<v2::PlaylistModel>().unwrap();
			let database = native_db::Builder::new()
				.create(&models, directory.join("polaris.ndb"))
				.unwrap();
			let transaction = database.rw_transaction().unwrap();
			transaction
				.insert(v2::PlaylistModel {
					owner: TEST_USER.to_owned(),
					name: TEST_PLAYLIST_NAME.to_owned(),
					is_public: true,
					created_at: Some(Duration::from_secs(1234)),
					duration: Duration::from_secs(42),
					num_songs_by_genre: [("Jazz".to_owned(), 2)].into(),
					virtual_paths: vec!["a.mp3".into(), "b.mp3".into()],
				})
				.unwrap();
			transaction.commit().unwrap();
		}

		for _ in 0..2 {
			let database = ndb::Manager::new(&directory).unwrap();
			let transaction = database.r_transaction().unwrap();
			let playlist = transaction
				.get()
				.primary::<PlaylistModel>((TEST_USER, TEST_PLAYLIST_NAME))
				.unwrap()
				.unwrap();
			assert!(playlist.is_public);
			assert_eq!(playlist.created_at, Some(Duration::from_secs(1234)));
			assert_eq!(playlist.duration, Duration::from_secs(42));
			assert_eq!(playlist.num_songs_by_genre["Jazz"], 2);
			assert_eq!(playlist.virtual_paths.len(), 2);
			assert!(playlist.description.is_empty());
		}
	}

	#[test]
	fn splits_genres_of_older_playlists() {
		let header = super::PlaylistHeader::from(PlaylistModel {
			num_songs_by_genre: [
				("House, Techno".to_owned(), 2),
				("techno".to_owned(), 1),
				("misc".to_owned(), 1),
			]
			.into(),
			virtual_paths: vec!["a.mp3".into(), "b.mp3".into(), "c.mp3".into()],
			..Default::default()
		});
		let expected = [("House".to_owned(), 2), ("Techno".to_owned(), 3)];
		assert_eq!(header.num_songs_by_genre, expected.into());
	}

	#[tokio::test]
	async fn can_edit_description() {
		let ctx = test::ContextBuilder::new(test_name!())
			.user(TEST_USER, TEST_PASSWORD, false)
			.build()
			.await;
		let manager = &ctx.playlist_manager;

		let save = |description: Option<&str>| {
			manager.save_playlist(
				TEST_PLAYLIST_NAME,
				TEST_USER,
				Vec::new(),
				Some(true),
				description.map(str::to_owned),
			)
		};
		let read = || async {
			let playlists = manager.list_playlists(TEST_USER).await.unwrap();
			assert_eq!(playlists.len(), 1);
			playlists[0].description.clone()
		};

		save(None).await.unwrap();
		assert_eq!(read().await, "");
		save(Some("First")).await.unwrap();
		assert_eq!(read().await, "First");

		// Overwriting without a description preserves it
		save(None).await.unwrap();
		assert_eq!(read().await, "First");

		manager
			.set_playlist_description(TEST_PLAYLIST_NAME, TEST_USER, "Second".to_owned())
			.await
			.unwrap();
		assert_eq!(read().await, "Second");
		assert!(manager.list_playlists(TEST_USER).await.unwrap()[0].is_public);

		let missing = manager
			.set_playlist_description("missing", TEST_USER, "Second".to_owned())
			.await;
		assert!(matches!(missing, Err(Error::PlaylistNotFound)));
	}
}
