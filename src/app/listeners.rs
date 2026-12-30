use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Clients are expected to report more often than this. Browsers may limit pages in the background to once per minute.
const EXPIRATION: Duration = Duration::from_secs(90);
const MAX_CLIENTS_PER_USER: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
	pub username: String,
	/// Virtual path of the song being played, if any
	pub song: Option<String>,
}

struct Client {
	song: Option<String>,
	last_seen: Instant,
}

/// Keeps track of who is using Polaris right now. This is never written to disk.
#[derive(Clone, Default)]
pub struct Manager {
	clients: Arc<Mutex<HashMap<String, HashMap<String, Client>>>>,
}

impl Manager {
	/// Remembers what a user is playing in one of their browser tabs or devices, and returns everyone who is online.
	pub fn report(&self, username: &str, client_id: &str, song: Option<String>) -> Vec<Listener> {
		self.report_at(username, client_id, song, Instant::now())
	}

	fn report_at(
		&self,
		username: &str,
		client_id: &str,
		song: Option<String>,
		now: Instant,
	) -> Vec<Listener> {
		let mut users = self.clients.lock().unwrap_or_else(|e| e.into_inner());

		users.retain(|_, clients| {
			clients.retain(|_, c| now.saturating_duration_since(c.last_seen) < EXPIRATION);
			!clients.is_empty()
		});

		let clients = users.entry(username.to_owned()).or_default();
		if clients.contains_key(client_id) || clients.len() < MAX_CLIENTS_PER_USER {
			clients.insert(
				client_id.to_owned(),
				Client {
					song,
					last_seen: now,
				},
			);
		}

		let mut listeners = Vec::new();
		for (username, clients) in users.iter() {
			let mut songs: Vec<_> = clients.values().filter_map(|c| c.song.clone()).collect();
			songs.sort();
			songs.dedup();
			if songs.is_empty() {
				listeners.push(Listener {
					username: username.clone(),
					song: None,
				});
			}
			listeners.extend(songs.into_iter().map(|song| Listener {
				username: username.clone(),
				song: Some(song),
			}));
		}
		listeners.sort_by(|a, b| (&a.username, &a.song).cmp(&(&b.username, &b.song)));
		listeners
	}
}

#[cfg(test)]
mod test {
	use super::*;

	fn listener(username: &str, song: Option<&str>) -> Listener {
		Listener {
			username: username.to_owned(),
			song: song.map(str::to_owned),
		}
	}

	#[test]
	fn lists_each_user_and_song_once() {
		let manager = Manager::default();
		manager.report("bob", "phone", None);
		manager.report("alice", "tab1", Some("a.mp3".to_owned()));
		manager.report("alice", "tab2", Some("a.mp3".to_owned()));
		assert_eq!(
			manager.report("alice", "tab3", None),
			vec![listener("alice", Some("a.mp3")), listener("bob", None)]
		);
	}

	#[test]
	fn forgets_clients_which_stop_reporting() {
		let manager = Manager::default();
		let start = Instant::now();
		manager.report_at("bob", "phone", Some("a.mp3".to_owned()), start);
		let listeners = manager.report_at("alice", "tab", None, start + EXPIRATION / 2);
		assert_eq!(listeners.len(), 2);
		let listeners = manager.report_at("alice", "tab", None, start + EXPIRATION);
		assert_eq!(listeners, vec![listener("alice", None)]);
	}

	#[test]
	fn limits_clients_per_user() {
		let manager = Manager::default();
		for i in 0..2 * MAX_CLIENTS_PER_USER {
			manager.report("bob", &i.to_string(), Some(i.to_string()));
		}
		assert_eq!(
			manager.report("bob", "one more", Some("a.mp3".to_owned())).len(),
			MAX_CLIENTS_PER_USER
		);
	}
}
