use http::{Method, Request};
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use std::collections::HashMap;
use std::path::Path;

use crate::server::dto;
use crate::server::dto::ThumbnailSize;

pub trait ProtocolVersion {
	fn header_value() -> i32;
}

pub struct V8;

impl ProtocolVersion for V8 {
	fn header_value() -> i32 {
		8
	}
}

pub fn web_index() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/")
		.body(())
		.unwrap()
}

pub fn docs_index() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api-docs")
		.body(())
		.unwrap()
}

pub fn version() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/version")
		.body(())
		.unwrap()
}

pub fn initial_setup() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/initial_setup")
		.body(())
		.unwrap()
}

pub fn login(username: &str, password: &str) -> Request<dto::Credentials> {
	let credentials = dto::Credentials {
		username: username.into(),
		password: password.into(),
	};
	Request::builder()
		.method(Method::POST)
		.uri("/api/auth")
		.body(credentials)
		.unwrap()
}

pub fn put_mount_dirs(dirs: Vec<dto::MountDir>) -> Request<Vec<dto::MountDir>> {
	Request::builder()
		.method(Method::PUT)
		.uri("/api/mount_dirs")
		.body(dirs)
		.unwrap()
}

pub fn collections() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/collections")
		.body(())
		.unwrap()
}

pub fn get_settings() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/settings")
		.body(())
		.unwrap()
}

pub fn put_settings(settings: dto::NewSettings) -> Request<dto::NewSettings> {
	Request::builder()
		.method(Method::PUT)
		.uri("/api/settings")
		.body(settings)
		.unwrap()
}

pub fn list_users() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/users")
		.body(())
		.unwrap()
}

pub fn create_user(new_user: dto::NewUser) -> Request<dto::NewUser> {
	Request::builder()
		.method(Method::POST)
		.uri("/api/user")
		.body(new_user)
		.unwrap()
}

pub fn update_user(username: &str, user_update: dto::UserUpdate) -> Request<dto::UserUpdate> {
	Request::builder()
		.method(Method::PUT)
		.uri(format!("/api/user/{}", username))
		.body(user_update)
		.unwrap()
}

pub fn delete_user(username: &str) -> Request<()> {
	Request::builder()
		.method(Method::DELETE)
		.uri(format!("/api/user/{}", username))
		.body(())
		.unwrap()
}

pub fn account() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/account")
		.body(())
		.unwrap()
}

pub fn set_display_name(display_name: &str) -> Request<dto::DisplayName> {
	Request::builder()
		.method(Method::PUT)
		.uri("/api/account/display_name")
		.body(dto::DisplayName {
			display_name: display_name.into(),
		})
		.unwrap()
}

pub fn change_password(current: &str, new: &str) -> Request<dto::PasswordChange> {
	Request::builder()
		.method(Method::PUT)
		.uri("/api/account/password")
		.body(dto::PasswordChange {
			current_password: current.into(),
			new_password: new.into(),
		})
		.unwrap()
}

pub fn trigger_index() -> Request<()> {
	Request::builder()
		.method(Method::POST)
		.uri("/api/trigger_index")
		.body(())
		.unwrap()
}

pub fn browse<VERSION: ProtocolVersion>(path: &Path) -> Request<()> {
	let path = path.to_string_lossy();
	let endpoint = format!("/api/browse/{}", url_encode(path.as_ref()));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn flatten<VERSION: ProtocolVersion>(path: &Path) -> Request<()> {
	let path = path.to_string_lossy();
	let endpoint = format!("/api/flatten/{}", url_encode(path.as_ref()));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn genres<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/genres")
		.body(())
		.unwrap()
}

pub fn genre<VERSION: ProtocolVersion>(genre: &str) -> Request<()> {
	let endpoint = format!("/api/genre/{}", url_encode(genre));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(endpoint)
		.body(())
		.unwrap()
}

pub fn genre_albums<VERSION: ProtocolVersion>(genre: &str) -> Request<()> {
	let endpoint = format!("/api/genre/{}/albums", url_encode(genre));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(endpoint)
		.body(())
		.unwrap()
}

pub fn genre_artists<VERSION: ProtocolVersion>(genre: &str) -> Request<()> {
	let endpoint = format!("/api/genre/{}/artists", url_encode(genre));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(endpoint)
		.body(())
		.unwrap()
}

pub fn genre_songs<VERSION: ProtocolVersion>(genre: &str) -> Request<()> {
	let endpoint = format!("/api/genre/{}/songs", url_encode(genre));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(endpoint)
		.body(())
		.unwrap()
}

pub fn random<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/albums/random")
		.body(())
		.unwrap()
}

pub fn long_albums<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/albums/long")
		.body(())
		.unwrap()
}

pub fn num_albums<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/albums/count")
		.body(())
		.unwrap()
}

pub fn album_genres<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/albums/genres")
		.body(())
		.unwrap()
}

pub fn mixes<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/mixes")
		.body(())
		.unwrap()
}

pub fn recent<VERSION: ProtocolVersion>() -> Request<()> {
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri("/api/albums/recent")
		.body(())
		.unwrap()
}

pub fn search<VERSION: ProtocolVersion>(query: &str) -> Request<()> {
	let endpoint = format!("/api/search/{}", url_encode(query));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn songs(songs: dto::GetSongsBulkInput) -> Request<dto::GetSongsBulkInput> {
	Request::builder()
		.method(Method::POST)
		.uri("/api/songs")
		.body(songs)
		.unwrap()
}

pub fn song_tags(songs: dto::GetSongsBulkInput) -> Request<dto::GetSongsBulkInput> {
	Request::builder()
		.method(Method::POST)
		.uri("/api/song_tags")
		.body(songs)
		.unwrap()
}

pub fn audio(path: &Path) -> Request<()> {
	let path = path.to_string_lossy();
	let endpoint = format!("/api/audio/{}", url_encode(path.as_ref()));
	Request::builder()
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn peaks(path: &Path) -> Request<()> {
	let path = path.to_string_lossy();
	let endpoint = format!("/api/peaks/{}", url_encode(path.as_ref()));
	Request::builder()
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn thumbnail(path: &Path, size: Option<ThumbnailSize>, pad: Option<bool>) -> Request<()> {
	let path = path.to_string_lossy();
	let mut params = String::new();
	if let Some(s) = size {
		params.push('?');
		match s {
			ThumbnailSize::Tiny => params.push_str("size=tiny"),
			ThumbnailSize::Small => params.push_str("size=small"),
			ThumbnailSize::Large => params.push_str("size=large"),
			ThumbnailSize::Native => params.push_str("size=native"),
		};
	}
	if let Some(p) = pad {
		if params.is_empty() {
			params.push('?');
		} else {
			params.push('&');
		}
		if p {
			params.push_str("pad=true");
		} else {
			params.push_str("pad=false");
		};
	}

	let endpoint = format!("/api/thumbnail/{}{}", url_encode(path.as_ref()), params);

	Request::builder()
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn listening(client_id: &str, song: Option<&str>) -> Request<dto::ListeningReport> {
	Request::builder()
		.method(Method::POST)
		.uri("/api/listening")
		.body(dto::ListeningReport {
			client_id: client_id.to_owned(),
			song: song.map(str::to_owned),
		})
		.unwrap()
}

pub fn history(before: Option<u64>, count: Option<usize>) -> Request<()> {
	let mut uri = "/api/history?".to_owned();
	if let Some(before) = before {
		uri.push_str(&format!("before={before}&"));
	}
	if let Some(count) = count {
		uri.push_str(&format!("count={count}"));
	}
	Request::builder()
		.method(Method::GET)
		.uri(uri)
		.body(())
		.unwrap()
}

pub fn playlists() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/playlists")
		.body(())
		.unwrap()
}

pub fn save_playlist(
	name: &str,
	playlist: dto::SavePlaylistInput,
) -> Request<dto::SavePlaylistInput> {
	let endpoint = format!("/api/playlist/{}", url_encode(name));
	Request::builder()
		.method(Method::PUT)
		.uri(&endpoint)
		.body(playlist)
		.unwrap()
}

pub fn read_playlist<VERSION: ProtocolVersion>(name: &str) -> Request<()> {
	let endpoint = format!("/api/playlist/{}", url_encode(name));
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn delete_playlist(name: &str) -> Request<()> {
	let endpoint = format!("/api/playlist/{}", url_encode(name));
	Request::builder()
		.method(Method::DELETE)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn public_playlists() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/playlists/public")
		.body(())
		.unwrap()
}

pub fn read_public_playlist<VERSION: ProtocolVersion>(owner: &str, name: &str) -> Request<()> {
	let endpoint = format!(
		"/api/playlists/public/{}/{}",
		url_encode(owner),
		url_encode(name)
	);
	Request::builder()
		.header("Accept-Version", VERSION::header_value())
		.method(Method::GET)
		.uri(&endpoint)
		.body(())
		.unwrap()
}

pub fn set_playlist_visibility(name: &str, is_public: bool) -> Request<dto::PlaylistVisibility> {
	let endpoint = format!("/api/playlist/{}/visibility", url_encode(name));
	Request::builder()
		.method(Method::PUT)
		.uri(&endpoint)
		.body(dto::PlaylistVisibility { is_public })
		.unwrap()
}

pub fn set_playlist_description(
	name: &str,
	description: &str,
) -> Request<dto::PlaylistDescription> {
	let endpoint = format!("/api/playlist/{}/description", url_encode(name));
	Request::builder()
		.method(Method::PUT)
		.uri(&endpoint)
		.body(dto::PlaylistDescription {
			description: description.to_owned(),
		})
		.unwrap()
}

pub fn export_playlists() -> Request<()> {
	Request::builder()
		.method(Method::GET)
		.uri("/api/playlists/export")
		.body(())
		.unwrap()
}

pub fn import_playlists(files: HashMap<String, Vec<u8>>) -> Request<Vec<u8>> {
	let mut body: Vec<u8> = vec![];
	for (name, mut data) in files {
		body.append(&mut "--frontier\r\n".bytes().collect());
		body.append(
			&mut format!("Content-Disposition: form-data; name=\"{name}\"\r\n")
				.bytes()
				.collect(),
		);
		body.append(
			&mut "Content-Type: application/octet-stream\r\n"
				.bytes()
				.collect(),
		);
		body.append(&mut "\r\n".bytes().collect());
		body.append(&mut data);
		body.append(&mut "\r\n".bytes().collect());
	}
	body.append(&mut "--frontier--\r\n".bytes().collect());

	Request::builder()
		.method(Method::PUT)
		.header("Content-Type", "multipart/form-data; boundary=frontier")
		.uri("/api/playlists/import")
		.body(body)
		.unwrap()
}

fn url_encode(input: &str) -> String {
	percent_encode(input.as_bytes(), NON_ALPHANUMERIC).to_string()
}
