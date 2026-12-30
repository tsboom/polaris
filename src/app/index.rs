use std::{
	collections::{BTreeSet, HashMap},
	path::{Path, PathBuf},
	sync::{Arc, Mutex, OnceLock, RwLock},
};

use log::{error, info};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::app::{scanner, Error};

mod album_groups;
mod browser;
mod collection;
mod dictionary;
mod long_albums;
mod query;
mod search;
mod storage;

pub use browser::File;
pub use collection::{
	Album, AlbumGenres, AlbumHeader, Artist, ArtistHeader, Genre, GenreHeader, Mixes, Song,
};
use storage::{store_song, AlbumKey, ArtistKey, GenreKey, InternPath, SongKey};

/// How many different choices of hidden collections to keep in memory
const MAX_VIEWS: usize = 16;

#[derive(Clone)]
pub struct Manager {
	index_file_path: PathBuf,
	index: Arc<RwLock<Index>>, // Not a tokio RwLock as we want to do CPU-bound work with Index and lock this inside spawn_blocking()
	hidden: Arc<BTreeSet<String>>,
}

impl Manager {
	pub async fn new(directory: &Path) -> Result<Self, Error> {
		tokio::fs::create_dir_all(directory)
			.await
			.map_err(|e| Error::Io(directory.to_owned(), e))?;

		let index_manager = Self {
			index_file_path: directory.join("collection.index"),
			index: Arc::default(),
			hidden: Arc::default(),
		};

		match index_manager.try_restore_index().await {
			Ok(true) => info!("Restored collection index from disk"),
			Ok(false) => info!("No existing collection index to restore"),
			Err(e) => error!("Failed to restore collection index: {}", e),
		};

		Ok(index_manager)
	}

	/// Leaves out music from the collections (mount directories) with these names.
	/// Songs, albums, artists and genres can still be requested by name, for example when they are in a playlist.
	pub fn hiding(&self, hidden: BTreeSet<String>) -> Self {
		Self {
			hidden: Arc::new(hidden),
			..self.clone()
		}
	}

	pub async fn is_index_empty(&self) -> bool {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				index.collection.num_songs() == 0
			}
		})
		.await
		.unwrap()
	}

	pub async fn replace_index(&self, new_index: Index) -> Result<(), Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let mut lock = index_manager.index.write().unwrap();
				*lock = new_index;
			}
		})
		.await
		.map_err(|e| e.into())
	}

	pub async fn persist_index(&self, index: &Index) -> Result<(), Error> {
		let serialized = match bitcode::serialize(index) {
			Ok(s) => s,
			Err(_) => return Err(Error::IndexSerialization),
		};
		tokio::fs::write(&self.index_file_path, &serialized[..])
			.await
			.map_err(|e| Error::Io(self.index_file_path.clone(), e))?;
		Ok(())
	}

	async fn try_restore_index(&self) -> Result<bool, Error> {
		match tokio::fs::try_exists(&self.index_file_path).await {
			Ok(true) => (),
			Ok(false) => return Ok(false),
			Err(e) => return Err(Error::Io(self.index_file_path.clone(), e)),
		};

		let serialized = tokio::fs::read(&self.index_file_path)
			.await
			.map_err(|e| Error::Io(self.index_file_path.clone(), e))?;

		let index = match bitcode::deserialize(&serialized[..]) {
			Ok(i) => i,
			Err(_) => return Err(Error::IndexDeserialization),
		};

		self.replace_index(index).await.unwrap();

		Ok(true)
	}

	pub async fn browse(&self, virtual_path: PathBuf) -> Result<Vec<browser::File>, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let is_root = virtual_path.as_os_str().is_empty();
				let mut files = index.browser.browse(&index.dictionary, virtual_path)?;
				if is_root {
					files.retain(|f| {
						let (File::Directory(path) | File::Song(path)) = f;
						!is_in_collections(path, &index_manager.hidden)
					});
				}
				Ok(files)
			}
		})
		.await
		.unwrap()
	}

	pub async fn flatten(&self, virtual_path: PathBuf) -> Result<Vec<PathBuf>, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let is_root = virtual_path.as_os_str().is_empty();
				let mut paths = index.browser.flatten(&index.dictionary, virtual_path)?;
				if is_root {
					paths.retain(|p| !is_in_collections(p, &index_manager.hidden));
				}
				Ok(paths)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_genres(&self) -> Vec<GenreHeader> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection.get_genres(&index.dictionary)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_genre(&self, name: String) -> Result<Genre, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let name = index
					.dictionary
					.get(&name)
					.ok_or_else(|| Error::GenreNotFound)?;
				let genre_key = GenreKey(name);
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection
					.get_genre(&index.dictionary, genre_key.clone())
					.or_else(|| index.collection.get_genre(&index.dictionary, genre_key))
					.ok_or_else(|| Error::GenreNotFound)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_albums(&self) -> Vec<AlbumHeader> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection.get_albums(&index.dictionary)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_num_albums(&self) -> usize {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection.num_albums()
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_long_albums(&self) -> Vec<AlbumHeader> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, lists) = index.resolve_view(&view);
				lists
					.long_albums
					.get_or_init(|| collection.get_long_albums(&index.dictionary))
					.clone()
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_mixes(&self) -> Mixes {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, lists) = index.resolve_view(&view);
				lists
					.mixes
					.get_or_init(|| collection.get_mixes(&index.dictionary))
					.clone()
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_album_genres(&self) -> Vec<AlbumGenres> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, lists) = index.resolve_view(&view);
				lists
					.album_genres
					.get_or_init(|| collection.get_album_genres(&index.dictionary))
					.clone()
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_artists(&self) -> Vec<ArtistHeader> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection.get_artists(&index.dictionary)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_artist(&self, name: String) -> Result<Artist, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let name = index
					.dictionary
					.get(name)
					.ok_or_else(|| Error::ArtistNotFound)?;
				let artist_key = ArtistKey(name);
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection
					.get_artist(&index.dictionary, artist_key.clone())
					.or_else(|| index.collection.get_artist(&index.dictionary, artist_key))
					.ok_or_else(|| Error::ArtistNotFound)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_album(&self, artists: Vec<String>, name: String) -> Result<Album, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let name = index
					.dictionary
					.get(&name)
					.ok_or_else(|| Error::AlbumNotFound)?;
				let album_key = AlbumKey {
					artists: artists
						.into_iter()
						.filter_map(|a| index.dictionary.get(a))
						.map(ArtistKey)
						.collect(),
					name,
				};
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				collection
					.get_album(&index.dictionary, album_key.clone())
					.or_else(|| index.collection.get_album(&index.dictionary, album_key))
					.ok_or_else(|| Error::AlbumNotFound)
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_random_albums(
		&self,
		seed: Option<u64>,
		offset: usize,
		count: usize,
	) -> Result<Vec<Album>, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				Ok(collection.get_random_albums(&index.dictionary, seed, offset, count))
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_recent_albums(
		&self,
		offset: usize,
		count: usize,
	) -> Result<Vec<Album>, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let view = index.get_view(&index_manager.hidden);
				let (collection, _) = index.resolve_view(&view);
				Ok(collection.get_recent_albums(&index.dictionary, offset, count))
			}
		})
		.await
		.unwrap()
	}

	pub async fn get_songs(&self, virtual_paths: Vec<PathBuf>) -> Vec<Result<Song, Error>> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				virtual_paths
					.into_iter()
					.map(|p| {
						p.get(&index.dictionary)
							.and_then(|virtual_path| {
								let key = SongKey { virtual_path };
								index.collection.get_song(&index.dictionary, key)
							})
							.ok_or_else(|| Error::SongNotFound)
					})
					.collect()
			}
		})
		.await
		.unwrap()
	}

	pub async fn search(&self, query: String) -> Result<Vec<PathBuf>, Error> {
		spawn_blocking({
			let index_manager = self.clone();
			move || {
				let index = index_manager.index.read().unwrap();
				let mut paths =
					index
						.search
						.find_songs(&index.collection, &index.dictionary, &query)?;
				paths.retain(|p| !is_in_collections(p, &index_manager.hidden));
				Ok(paths)
			}
		})
		.await
		.unwrap()
	}
}

#[derive(Default, Serialize, Deserialize)]
pub struct Index {
	pub dictionary: dictionary::Dictionary,
	pub browser: browser::Browser,
	pub collection: collection::Collection,
	pub search: search::Search,
	#[serde(skip)]
	lists: Lists,
	/// By the names of the hidden collections
	#[serde(skip)]
	views: Mutex<HashMap<BTreeSet<String>, Arc<View>>>,
}

/// Worked out when first needed, and again after the collection changes
#[derive(Default)]
struct Lists {
	long_albums: OnceLock<Vec<AlbumHeader>>,
	mixes: OnceLock<Mixes>,
	album_genres: OnceLock<Vec<AlbumGenres>>,
}

/// What is left without the hidden collections
struct View {
	collection: collection::Collection,
	lists: Lists,
}

/// Mount directories are at the root of virtual paths
fn is_in_collections(virtual_path: &Path, names: &BTreeSet<String>) -> bool {
	!names.is_empty()
		&& virtual_path
			.components()
			.next()
			.and_then(|c| c.as_os_str().to_str())
			.is_some_and(|name| names.contains(name))
}

impl Index {
	fn get_view(&self, hidden: &BTreeSet<String>) -> Option<Arc<View>> {
		if hidden.is_empty() {
			return None;
		}
		let mut views = self.views.lock().unwrap();
		if let Some(view) = views.get(hidden) {
			return Some(view.clone());
		}
		if views.len() >= MAX_VIEWS {
			views.clear();
		}
		let view = Arc::new(View {
			collection: self.collection.without(&self.dictionary, hidden),
			lists: Lists::default(),
		});
		views.insert(hidden.clone(), view.clone());
		Some(view)
	}

	fn resolve_view<'a>(
		&'a self,
		view: &'a Option<Arc<View>>,
	) -> (&'a collection::Collection, &'a Lists) {
		match view {
			Some(view) => (&view.collection, &view.lists),
			None => (&self.collection, &self.lists),
		}
	}
}

#[derive(Default, Clone)]
pub struct Builder {
	dictionary_builder: dictionary::Builder,
	browser_builder: browser::Builder,
	collection_builder: collection::Builder,
	search_builder: search::Builder,
}

impl Builder {
	pub fn add_directory(&mut self, directory: scanner::Directory) {
		self.browser_builder
			.add_directory(&mut self.dictionary_builder, directory);
	}

	pub fn add_song(&mut self, scanner_song: scanner::Song) {
		if let Some(storage_song) = store_song(&mut self.dictionary_builder, &scanner_song) {
			self.browser_builder
				.add_song(&mut self.dictionary_builder, &scanner_song);
			self.collection_builder.add_song(&storage_song);
			self.search_builder.add_song(&scanner_song, &storage_song);
		}
	}

	pub fn build(self) -> Index {
		let dictionary = self.dictionary_builder.build();
		let collection = self.collection_builder.build(&dictionary);
		Index {
			dictionary,
			browser: self.browser_builder.build(),
			collection,
			search: self.search_builder.build(),
			lists: Lists::default(),
			views: Mutex::default(),
		}
	}
}

#[cfg(test)]
mod test {
	use crate::{
		app::{index, test},
		test_name,
	};

	#[tokio::test]
	async fn can_persist_index() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		assert!(!ctx.index_manager.try_restore_index().await.unwrap());
		let index = index::Builder::default().build();
		ctx.index_manager.persist_index(&index).await.unwrap();
		assert!(ctx.index_manager.try_restore_index().await.unwrap());
	}
}
