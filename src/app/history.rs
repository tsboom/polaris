use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::error;
use native_db::*;
use native_model::{native_model, Model};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;

use crate::app::{index, Error};

/// Songs which were skipped sooner than this are left out
const MIN_LISTENING_TIME: Duration = Duration::from_secs(20);
/// Clients are expected to report more often than this
const EXPIRATION: Duration = Duration::from_secs(90);
/// Playing the same song again this soon isn't a new entry. This may also be a page that was reloaded.
const REPEAT_WINDOW: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_PLAYS_PER_USER: usize = 5_000;
const MAX_CLIENTS_PER_USER: usize = 20;

/// A song that a user has listened to
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Play {
	pub virtual_path: PathBuf,
	pub played_at: u64, // Milliseconds since UNIX epoch
}

/// Everything that one user has listened to, oldest first
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[native_model(id = 1, version = 1)]
#[native_db]
pub struct HistoryModel {
	#[primary_key]
	pub username: String,
	pub plays: Vec<Play>,
}

static MODELS: LazyLock<Models> = LazyLock::new(|| {
	let mut models = Models::new();
	models.define::<HistoryModel>().unwrap();
	models
});

/// What a browser tab or device is playing
#[derive(Clone, Debug)]
struct Listening {
	play: Play,
	is_playing: bool,
	is_saved: bool,
	listening_time: Duration,
	last_seen: Instant,
}

type Clients = HashMap<String, HashMap<String, Listening>>;

/// Remembers what each user has listened to. This is kept apart from the playlists database, so that versions of
/// Polaris without this feature can still read that one.
#[derive(Clone)]
pub struct Manager {
	index_manager: index::Manager,
	database: Arc<Database<'static>>,
	clients: Arc<Mutex<Clients>>,
}

impl Manager {
	pub fn new(directory: &Path, index_manager: index::Manager) -> Result<Self, Error> {
		std::fs::create_dir_all(directory).map_err(|e| Error::Io(directory.to_owned(), e))?;
		let database = native_db::Builder::new()
			.create(&MODELS, directory.join("history.ndb"))
			.map_err(|e| Error::NativeDatabaseCreation(Box::new(e)))?;
		Ok(Self {
			index_manager,
			database: Arc::new(database),
			clients: Arc::default(),
		})
	}

	/// Clients call this regularly while a song is playing, and when it starts or stops.
	pub async fn report(&self, username: &str, client_id: &str, song: Option<&str>) {
		let now = SystemTime::now()
			.duration_since(UNIX_EPOCH)
			.unwrap_or_default();
		let play = {
			let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
			update_client(
				&mut clients,
				username,
				client_id,
				song.map(|s| Play {
					virtual_path: s.into(),
					played_at: now.as_millis() as u64,
				}),
				Instant::now(),
			)
		};
		let Some(play) = play else {
			return;
		};
		// Clients could send anything
		let songs = self
			.index_manager
			.get_songs(vec![play.virtual_path.clone()])
			.await;
		if !songs.iter().all(|s| s.is_ok()) {
			return;
		}
		if let Err(e) = self.add_play(username, play).await {
			error!("Could not save listening history: {e}");
		}
	}

	pub async fn add_play(&self, username: &str, play: Play) -> Result<(), Error> {
		let database = self.database.clone();
		let username = username.to_owned();
		spawn_blocking(move || {
			let transaction = database.rw_transaction()?;
			let mut history = transaction
				.get()
				.primary::<HistoryModel>(username.clone())?
				.unwrap_or(HistoryModel {
					username,
					plays: Vec::new(),
				});
			if insert_play(&mut history.plays, play) {
				transaction.upsert::<HistoryModel>(history)?;
				transaction.commit()?;
			}
			Ok(())
		})
		.await?
		.map_err(|e: db_type::Error| Error::NativeDatabase(Box::new(e)))
	}

	/// Most recent first, and only those from before a time in milliseconds since UNIX epoch, if specified.
	pub async fn get_plays(
		&self,
		username: &str,
		before: Option<u64>,
		count: usize,
	) -> Result<Vec<Play>, Error> {
		let database = self.database.clone();
		let username = username.to_owned();
		spawn_blocking(move || {
			let transaction = database.r_transaction()?;
			let history = transaction.get().primary::<HistoryModel>(username)?;
			let plays = history.map(|h| h.plays).unwrap_or_default();
			Ok(plays
				.into_iter()
				.rev()
				.filter(|p| before.map_or(true, |b| p.played_at < b))
				.take(count)
				.collect())
		})
		.await?
		.map_err(|e: db_type::Error| Error::NativeDatabase(Box::new(e)))
	}

	/// Removes everything about a user, so that nobody else can see it by getting the same username.
	pub async fn delete_user(&self, username: &str) -> Result<(), Error> {
		self.clients
			.lock()
			.unwrap_or_else(|e| e.into_inner())
			.remove(username);
		let database = self.database.clone();
		let username = username.to_owned();
		spawn_blocking(move || {
			let transaction = database.rw_transaction()?;
			if let Some(history) = transaction.get().primary::<HistoryModel>(username)? {
				transaction.remove::<HistoryModel>(history)?;
				transaction.commit()?;
			}
			Ok(())
		})
		.await?
		.map_err(|e: db_type::Error| Error::NativeDatabase(Box::new(e)))
	}
}

/// Returns a song once it was listened to for long enough
fn update_client(
	clients: &mut Clients,
	username: &str,
	client_id: &str,
	song: Option<Play>,
	now: Instant,
) -> Option<Play> {
	clients.retain(|_, clients| {
		clients.retain(|_, c| now.saturating_duration_since(c.last_seen) < EXPIRATION);
		!clients.is_empty()
	});

	let user_clients = clients.entry(username.to_owned()).or_default();
	let mut previous = user_clients.remove(client_id);
	let mut finished = None;
	if let Some(listening) = &mut previous {
		if listening.is_playing {
			listening.listening_time += now.saturating_duration_since(listening.last_seen);
		}
		if !listening.is_saved && listening.listening_time >= MIN_LISTENING_TIME {
			listening.is_saved = true;
			finished = Some(listening.play.clone());
		}
	}

	let next = match (previous, song) {
		// Pausing a song and going on with it later counts once
		(Some(p), None) => Some(Listening {
			is_playing: false,
			last_seen: now,
			..p
		}),
		(Some(p), Some(play)) if p.play.virtual_path == play.virtual_path => Some(Listening {
			is_playing: true,
			last_seen: now,
			..p
		}),
		(_, Some(play)) => Some(Listening {
			play,
			is_playing: true,
			is_saved: false,
			listening_time: Duration::ZERO,
			last_seen: now,
		}),
		(None, None) => None,
	};
	if let Some(listening) = next {
		if user_clients.len() < MAX_CLIENTS_PER_USER {
			user_clients.insert(client_id.to_owned(), listening);
		}
	}

	finished
}

/// Returns whether anything changed
fn insert_play(plays: &mut Vec<Play>, play: Play) -> bool {
	// Songs are saved a while after they started, so those from several devices may arrive in a different order
	let index = plays.partition_point(|p| p.played_at <= play.played_at);
	if let Some(previous) = index.checked_sub(1).map(|i| &plays[i]) {
		let elapsed = Duration::from_millis(play.played_at - previous.played_at);
		if previous.virtual_path == play.virtual_path && elapsed < REPEAT_WINDOW {
			return false;
		}
	}
	plays.insert(index, play);
	let num_excess = plays.len().saturating_sub(MAX_PLAYS_PER_USER);
	plays.drain(..num_excess);
	true
}

#[cfg(test)]
mod test {
	use super::*;
	use crate::app::test;
	use crate::test_name;

	fn play(path: &str, played_at: u64) -> Play {
		Play {
			virtual_path: path.into(),
			played_at,
		}
	}

	#[test]
	fn skipped_songs_do_not_count() {
		let mut clients = Clients::default();
		let start = Instant::now();
		let at = |seconds| start + Duration::from_secs(seconds);
		let mut report = |song, time| update_client(&mut clients, "bob", "tab", song, time);
		assert_eq!(report(Some(play("a.mp3", 0)), at(0)), None);
		assert_eq!(report(Some(play("b.mp3", 5)), at(5)), None);
		assert_eq!(
			report(Some(play("c.mp3", 30)), at(30)),
			Some(play("b.mp3", 5))
		);
		assert_eq!(report(None, at(40)), None);
	}

	#[test]
	fn songs_count_once_despite_pauses() {
		let mut clients = Clients::default();
		let start = Instant::now();
		let at = |seconds| start + Duration::from_secs(seconds);
		let mut report = |song, time| update_client(&mut clients, "bob", "tab", song, time);
		assert_eq!(report(Some(play("a.mp3", 0)), at(0)), None);
		assert_eq!(report(None, at(15)), None);
		// Time spent paused is left out
		assert_eq!(report(None, at(75)), None);
		assert_eq!(report(Some(play("a.mp3", 80)), at(80)), None);
		assert_eq!(
			report(Some(play("a.mp3", 90)), at(90)),
			Some(play("a.mp3", 0))
		);
		assert_eq!(report(Some(play("a.mp3", 110)), at(110)), None);
		assert_eq!(report(None, at(130)), None);
	}

	#[test]
	fn forgets_clients_which_stop_reporting() {
		let mut clients = Clients::default();
		let start = Instant::now();
		update_client(&mut clients, "bob", "tab", Some(play("a.mp3", 0)), start);
		let later = start + EXPIRATION;
		let finished = update_client(&mut clients, "bob", "tab", None, later);
		assert_eq!(finished, None);
	}

	#[test]
	fn plays_stay_in_order_without_repeats() {
		let mut plays = Vec::new();
		assert!(insert_play(&mut plays, play("a.mp3", 1000)));
		assert!(insert_play(&mut plays, play("c.mp3", 3000)));
		assert!(insert_play(&mut plays, play("b.mp3", 2000)));
		assert!(!insert_play(&mut plays, play("c.mp3", 4000)));
		assert!(insert_play(&mut plays, play("a.mp3", 5000)));
		let much_later = 5000 + REPEAT_WINDOW.as_millis() as u64;
		assert!(insert_play(&mut plays, play("a.mp3", much_later)));
		assert_eq!(
			plays,
			vec![
				play("a.mp3", 1000),
				play("b.mp3", 2000),
				play("c.mp3", 3000),
				play("a.mp3", 5000),
				play("a.mp3", much_later),
			]
		);
	}

	#[test]
	fn forgets_the_oldest_plays() {
		let mut plays = Vec::new();
		for i in 0..MAX_PLAYS_PER_USER as u64 + 5 {
			insert_play(&mut plays, play(&i.to_string(), i));
		}
		assert_eq!(plays.len(), MAX_PLAYS_PER_USER);
		assert_eq!(plays[0], play("5", 5));
	}

	#[tokio::test]
	async fn users_have_their_own_history() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let manager = &ctx.history_manager;
		// Similar names must not be mixed up
		manager.add_play("al", play("a.mp3", 1)).await.unwrap();
		manager.add_play("al", play("b.mp3", 2)).await.unwrap();
		manager.add_play("alice", play("c.mp3", 3)).await.unwrap();

		let plays = manager.get_plays("al", None, 10).await.unwrap();
		assert_eq!(plays, vec![play("b.mp3", 2), play("a.mp3", 1)]);
		let plays = manager.get_plays("al", Some(2), 10).await.unwrap();
		assert_eq!(plays, vec![play("a.mp3", 1)]);
		let plays = manager.get_plays("al", None, 1).await.unwrap();
		assert_eq!(plays, vec![play("b.mp3", 2)]);
		assert!(manager.get_plays("a", None, 10).await.unwrap().is_empty());

		manager.delete_user("al").await.unwrap();
		assert!(manager.get_plays("al", None, 10).await.unwrap().is_empty());
		assert_eq!(manager.get_plays("alice", None, 10).await.unwrap().len(), 1);
	}

	#[tokio::test]
	async fn history_survives_a_restart() {
		let ctx = test::ContextBuilder::new(test_name!());
		let directory = ctx.test_directory.clone();
		let index_manager = index::Manager::new(&directory).await.unwrap();
		{
			let manager = Manager::new(&directory, index_manager.clone()).unwrap();
			manager.add_play("bob", play("a.mp3", 1)).await.unwrap();
		}
		let manager = Manager::new(&directory, index_manager).unwrap();
		let plays = manager.get_plays("bob", None, 10).await.unwrap();
		assert_eq!(plays, vec![play("a.mp3", 1)]);
	}
}
