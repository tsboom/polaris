use std::collections::HashMap;
use std::path::PathBuf;

use axum::{
	extract::{multipart::MultipartError, DefaultBodyLimit, Multipart, Path, Query, State},
	response::{IntoResponse, Response},
	routing::get,
	Json,
};
use axum_extra::headers::Range;
use axum_extra::TypedHeader;
use axum_range::{KnownSize, Ranged};
use http::{header, HeaderMap};
use rayon::prelude::*;
use regex::Regex;
use tokio::io::AsyncSeekExt;
use tower_http::{compression::CompressionLayer, CompressionLevel};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
	app::{
		aiff, auth, config, ddns, history, index, listeners, peaks, playlist, scanner, song_tags,
		thumbnail, App,
	},
	server::{
		dto, error::APIError, APIMajorVersion, API_ARRAY_SEPARATOR, API_MAJOR_VERSION,
		API_MINOR_VERSION,
	},
	utils::{get_audio_format, AudioFormat},
};

use super::auth::{AdminRights, Auth};
use super::visible::Visible;

pub fn router() -> OpenApiRouter<App> {
	OpenApiRouter::new()
		// Configuration
		.routes(routes!(get_version))
		.routes(routes!(get_initial_setup))
		.routes(routes!(get_settings, put_settings))
		.routes(routes!(get_mount_dirs, put_mount_dirs))
		.routes(routes!(get_collections))
		.routes(routes!(post_trigger_index))
		.routes(routes!(get_index_status))
		// User management
		.routes(routes!(post_auth))
		.routes(routes!(post_user))
		.routes(routes!(delete_user, put_user))
		.routes(routes!(get_users))
		.routes(routes!(get_account))
		.routes(routes!(put_account_display_name))
		.routes(routes!(put_account_password))
		.routes(routes!(post_listening))
		.routes(routes!(get_history))
		// File browser
		.routes(routes!(get_browse_root))
		.routes(routes!(get_browse))
		.routes(routes!(get_flatten_root))
		.routes(routes!(get_flatten))
		// Semantic
		.routes(routes!(get_albums))
		.routes(routes!(get_num_albums))
		.routes(routes!(get_long_albums))
		.routes(routes!(get_mixes))
		.routes(routes!(get_album_genres))
		.routes(routes!(get_recent_albums))
		.routes(routes!(get_random_albums))
		.routes(routes!(get_artists))
		.routes(routes!(get_artist))
		.routes(routes!(get_album))
		.routes(routes!(get_genres))
		.routes(routes!(get_genre))
		.routes(routes!(get_genre_albums))
		.routes(routes!(get_genre_artists))
		.routes(routes!(get_genre_songs))
		.route("/random", get(get_random_albums)) // Deprecated
		.route("/recent", get(get_recent_albums)) // Deprecated
		// Search
		.routes(routes!(get_search))
		// Playlist management
		.routes(routes!(get_playlists))
		.routes(routes!(get_public_playlists))
		.routes(routes!(get_public_playlist))
		.routes(routes!(put_playlist, get_playlist, delete_playlist))
		.routes(routes!(put_playlist_visibility))
		.routes(routes!(put_playlist_description))
		.routes(routes!(export_playlists))
		.routes(routes!(import_playlists))
		// Media
		.routes(routes!(get_songs))
		.routes(routes!(get_song_tags))
		.routes(routes!(get_peaks))
		.routes(routes!(get_thumbnail))
		// Layers
		.layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
		.layer(DefaultBodyLimit::max(10 * 1024 * 1024)) // 10MB
		// Uncompressed
		.routes(routes!(get_audio))
}

#[utoipa::path(
	get,
	path = "/version",
	tag = "Configuration",
	description = "Returns the latest Polaris API version supported by this server.\n\nThe specification of this endpoint is guaranteed to remain consistent all API versions.",
	responses(
		(status = 200, body = dto::Version),
	),
)]
async fn get_version() -> Json<dto::Version> {
	let current_version = dto::Version {
		major: API_MAJOR_VERSION,
		minor: API_MINOR_VERSION,
	};
	Json(current_version)
}

#[utoipa::path(
	get,
	path = "/initial_setup",
	tag = "Configuration",
	description = "Returns the current state of the initial setup flow.",
	responses(
		(status = 200, body = dto::InitialSetup),
	),
)]
async fn get_initial_setup(
	State(config_manager): State<config::Manager>,
) -> Result<Json<dto::InitialSetup>, APIError> {
	let initial_setup = {
		let users = config_manager.get_users().await;
		let has_any_admin = users.iter().any(|u| u.admin == Some(true));
		dto::InitialSetup {
			has_any_users: has_any_admin,
		}
	};
	Ok(Json(initial_setup))
}

#[utoipa::path(
	get,
	path = "/settings",
	tag = "Configuration",
	description = "Reads current server settings.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = dto::Settings),
	),
)]
async fn get_settings(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
) -> Result<Json<dto::Settings>, APIError> {
	let settings = dto::Settings {
		album_art_pattern: config_manager
			.get_index_album_art_pattern()
			.await
			.as_str()
			.to_owned(),
		ddns_update_url: config_manager
			.get_ddns_update_url()
			.await
			.as_ref()
			.map(http::Uri::to_string)
			.unwrap_or_default(),
	};
	Ok(Json(settings))
}

#[utoipa::path(
	put,
	path = "/settings",
	tag = "Configuration",
	description = "Amends the server settings. \n\n`null` fields are left unchanged.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::NewSettings,
)]
async fn put_settings(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
	State(ddns_manager): State<ddns::Manager>,
	Json(new_settings): Json<dto::NewSettings>,
) -> Result<(), APIError> {
	if let Some(pattern) = new_settings.album_art_pattern {
		let Ok(regex) = Regex::new(&pattern) else {
			return Err(APIError::InvalidAlbumArtPattern);
		};
		config_manager.set_index_album_art_pattern(regex).await?;
	}

	if let Some(url_string) = new_settings.ddns_update_url {
		let uri = match url_string.trim() {
			"" => None,
			u => Some(http::Uri::try_from(u).or(Err(APIError::InvalidDDNSURL))?),
		};
		config_manager.set_ddns_update_url(uri).await?;
		ddns_manager.update_ddns().await?;
	}

	Ok(())
}

#[utoipa::path(
	get,
	path = "/mount_dirs",
	tag = "Configuration",
	description = "Returns the list of directories Polaris indexes music from.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::MountDir>),
	),
)]
async fn get_mount_dirs(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
) -> Result<Json<Vec<dto::MountDir>>, APIError> {
	let mount_dirs = config_manager.get_mounts().await;
	let mount_dirs = mount_dirs.into_iter().map(|m| m.into()).collect();
	Ok(Json(mount_dirs))
}

#[utoipa::path(
	put,
	path = "/mount_dirs",
	tag = "Configuration",
	description = "Replaces the list of directories Polaris indexes music from.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = Vec<dto::MountDir>,
)]
async fn put_mount_dirs(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
	new_mount_dirs: Json<Vec<dto::MountDir>>,
) -> Result<(), APIError> {
	let new_mount_dirs: Vec<config::storage::MountDir> =
		new_mount_dirs.iter().cloned().map(|m| m.into()).collect();
	config_manager.set_mounts(new_mount_dirs).await?;
	Ok(())
}

#[utoipa::path(
	get,
	path = "/collections",
	tag = "Collection",
	description = "Lists the names of the directories Polaris indexes music from. Requests for music can leave some of them out by listing their names in an `X-Hidden-Collections` header, as a JSON array.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<String>),
	),
)]
async fn get_collections(
	_auth: Auth,
	State(config_manager): State<config::Manager>,
) -> Json<Vec<String>> {
	let mounts = config_manager.get_mounts().await;
	Json(mounts.into_iter().map(|m| m.name).collect())
}

#[utoipa::path(
	post,
	path = "/auth",
	tag = "User Management",
	description = "Signs in a user. Tokens returned by this endpoint are required by most other endpoints.",
	responses(
		(status = 200, body = dto::Authorization),
		(status = 401),
	),
)]
async fn post_auth(
	State(config_manager): State<config::Manager>,
	credentials: Json<dto::Credentials>,
) -> Result<Json<dto::Authorization>, APIError> {
	let username = credentials.username.clone();

	let auth::Token(token) = config_manager
		.login(&credentials.username, &credentials.password)
		.await?;
	let user = config_manager.get_user(&credentials.username).await?;
	let is_admin = user.is_admin();

	let authorization = dto::Authorization {
		username: username.clone(),
		token,
		is_admin,
	};

	Ok(Json(authorization))
}

#[utoipa::path(
	get,
	path = "/users",
	tag = "User Management",
	description = "Lists existing user accounts.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::User>),
	),
)]
async fn get_users(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
) -> Result<Json<Vec<dto::User>>, APIError> {
	let users = config_manager.get_users().await;
	let users = users.into_iter().map(|u| u.into()).collect();
	Ok(Json(users))
}

#[utoipa::path(
	post,
	path = "/user",
	tag = "User Management",
	description = "Creates a new user account.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::NewUser,
	responses(
		(status = 200),
		(status = 400),
		(status = 409)
	)
)]
async fn post_user(
	_admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
	State(history_manager): State<history::Manager>,
	Json(new_user): Json<dto::NewUser>,
) -> Result<(), APIError> {
	config_manager
		.create_user(&new_user.name, &new_user.password, new_user.admin)
		.await?;
	// Users can also be removed by editing the configuration file, which leaves their history behind
	history_manager.delete_user(&new_user.name).await?;
	Ok(())
}

#[utoipa::path(
	put,
	path = "/user/{name}",
	tag = "User Management",
	description = "Amends an existing user account.\n\n`null` fields are left unchanged.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::UserUpdate,
	responses(
		(status = 200),
		(status = 404),
		(status = 409)
	)
)]
async fn put_user(
	admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
	Path(name): Path<String>,
	user_update: Json<dto::UserUpdate>,
) -> Result<(), APIError> {
	if let Some(auth) = &admin_rights.get_auth() {
		if auth.get_username() == name.as_str() && user_update.new_is_admin == Some(false) {
			return Err(APIError::OwnAdminPrivilegeRemoval);
		}
	}

	if let Some(password) = &user_update.new_password {
		config_manager.set_password(&name, password).await?;
	}

	if let Some(is_admin) = &user_update.new_is_admin {
		config_manager.set_is_admin(&name, *is_admin).await?;
	}

	Ok(())
}

#[utoipa::path(
	delete,
	path = "/user/{name}",
	tag = "User Management",
	description = "Deletes a user account.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200),
		(status = 404),
		(status = 409)
	)
)]
async fn delete_user(
	admin_rights: AdminRights,
	State(config_manager): State<config::Manager>,
	State(history_manager): State<history::Manager>,
	Path(name): Path<String>,
) -> Result<(), APIError> {
	if let Some(auth) = &admin_rights.get_auth() {
		if auth.get_username() == name.as_str() {
			return Err(APIError::DeletingOwnAccount);
		}
	}
	config_manager.delete_user(&name).await?;
	history_manager.delete_user(&name).await?;
	Ok(())
}

#[utoipa::path(
	get,
	path = "/account",
	tag = "User Management",
	description = "Describes the account of the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = dto::Account),
	)
)]
async fn get_account(
	auth: Auth,
	State(config_manager): State<config::Manager>,
) -> Result<Json<dto::Account>, APIError> {
	let user = config_manager.get_user(auth.get_username()).await?;
	Ok(Json(dto::Account {
		username: user.name,
		display_name: user.display_name,
	}))
}

#[utoipa::path(
	put,
	path = "/account/display_name",
	tag = "User Management",
	description = "Chooses the name that other people see for the current user, who still signs in with the same username.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::DisplayName,
	responses(
		(status = 200),
		(status = 400),
		(status = 409)
	)
)]
async fn put_account_display_name(
	auth: Auth,
	State(config_manager): State<config::Manager>,
	Json(input): Json<dto::DisplayName>,
) -> Result<(), APIError> {
	config_manager
		.set_display_name(auth.get_username(), &input.display_name)
		.await?;
	Ok(())
}

#[utoipa::path(
	put,
	path = "/account/password",
	tag = "User Management",
	description = "Changes the password of the current user. All existing tokens of this user stop working, so the response contains a new one.\n\nNew passwords need at least 10 characters, with a letter and something other than a letter. They must not contain the username or common passwords.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::PasswordChange,
	responses(
		(status = 200, body = dto::Authorization),
		(status = 400),
		(status = 403)
	)
)]
async fn put_account_password(
	auth: Auth,
	State(config_manager): State<config::Manager>,
	Json(input): Json<dto::PasswordChange>,
) -> Result<Json<dto::Authorization>, APIError> {
	let username = auth.get_username();
	config_manager
		.change_password(username, &input.current_password, &input.new_password)
		.await?;
	let auth::Token(token) = config_manager.login(username, &input.new_password).await?;
	let is_admin = config_manager.get_user(username).await?.is_admin();
	Ok(Json(dto::Authorization {
		username: username.clone(),
		token,
		is_admin,
	}))
}

#[utoipa::path(
	post,
	path = "/trigger_index",	
	tag = "Configuration",
	description = "Starts a scan of the mount directories that contain music files. If a scan is already in progress, it will be interrupted.\n\nThe music collection will update after the scan is fully completed.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
)]
async fn post_trigger_index(
	_admin_rights: AdminRights,
	State(scanner): State<scanner::Scanner>,
) -> Result<(), APIError> {
	scanner.try_trigger_scan();
	Ok(())
}

#[utoipa::path(
	get,
	path = "/index_status",
	tag = "Configuration",
	description = "Returns the current state of the collection scanning process.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = dto::IndexStatus),
	)
)]
async fn get_index_status(
	_admin_rights: AdminRights,
	State(scanner): State<scanner::Scanner>,
) -> Result<Json<dto::IndexStatus>, APIError> {
	Ok(Json(scanner.get_status().await.into()))
}

const SONG_LIST_CAPACITY: usize = 200;

async fn make_song_list(paths: Vec<PathBuf>, index_manager: &index::Manager) -> dto::SongList {
	let first_paths = paths.iter().take(SONG_LIST_CAPACITY).cloned().collect();
	let first_songs = index_manager
		.get_songs(first_paths)
		.await
		.into_iter()
		.filter_map(Result::ok)
		.map(dto::Song::from)
		.collect();
	dto::SongList { paths, first_songs }
}

#[utoipa::path(
	get,
	path = "/browse",
	tag = "File Browser",
	description = "Reads the content of the top-level directory in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8)
	),
	responses(
		(status = 200, body = Vec<dto::BrowserEntry>),
	)
)]
async fn get_browse_root(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::BrowserEntry>>, APIError> {
	let entries = index_manager
		.browse(PathBuf::new())
		.await?
		.into_iter()
		.map(|f| f.into())
		.collect();
	Ok(Json(entries))
}

#[utoipa::path(
	get,
	path = "/browse/{*path}",
	tag = "File Browser",
	description = "Reads the content of a directory in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		("path", allow_reserved, example = "my_music/classical/beethoven"),
	),
	responses(
		(status = 200, body = Vec<dto::BrowserEntry>),
	)
)]
async fn get_browse(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
	Path(path): Path<PathBuf>,
) -> Result<Json<Vec<dto::BrowserEntry>>, APIError> {
	let entries = index_manager
		.browse(path)
		.await?
		.into_iter()
		.map(|f| f.into())
		.collect();
	Ok(Json(entries))
}

#[utoipa::path(
	get,
	path = "/flatten",
	tag = "File Browser",
	description = "Recursively lists all the songs in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
	),
	responses(
		(status = 200, body = dto::SongList),
	)
)]
async fn get_flatten_root(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
) -> Result<Json<dto::SongList>, APIError> {
	let paths = index_manager.flatten(PathBuf::new()).await?;
	Ok(Json(make_song_list(paths, &index_manager).await))
}

#[utoipa::path(
	get,
	path = "/flatten/{*path}",
	tag = "File Browser",
	description = "Recursively lists all the songs within a directory of the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		("path", allow_reserved, example = "my_music/classical/beethoven"),
	),
	responses(
		(status = 200, body = dto::SongList),
	)
)]
async fn get_flatten(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
	Path(path): Path<PathBuf>,
) -> Result<Json<dto::SongList>, APIError> {
	let paths = index_manager.flatten(path).await?;
	Ok(Json(make_song_list(paths, &index_manager).await))
}

#[utoipa::path(
	get,
	path = "/albums",
	tag = "Collection",
	description = "Lists all albums in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::AlbumHeader>),
	)
)]
async fn get_albums(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::AlbumHeader>>, APIError> {
	let albums = index_manager
		.get_albums()
		.await
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/albums/count",
	tag = "Collection",
	description = "Returns the number of albums in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = usize),
	)
)]
async fn get_num_albums(_auth: Auth, Visible(index_manager): Visible) -> Json<usize> {
	Json(index_manager.get_num_albums().await)
}

#[utoipa::path(
	get,
	path = "/albums/long",
	tag = "Collection",
	description = "Lists albums with more than four different songs that last over half an hour. Remixes and other versions of a song do not count as different songs.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::AlbumHeader>),
	)
)]
async fn get_long_albums(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::AlbumHeader>>, APIError> {
	let albums = index_manager
		.get_long_albums()
		.await
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/mixes",
	tag = "Collection",
	description = "Lists songs that last over half an hour. Genres of songs without a genre tag are guessed from other songs by the same artist.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = dto::Mixes),
	)
)]
async fn get_mixes(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<dto::Mixes>, APIError> {
	let mixes = index_manager.get_mixes().await;
	Ok(Json(dto::Mixes {
		songs: make_song_list(mixes.paths, &index_manager).await,
		guessed_genres: mixes.guessed_genres,
	}))
}

#[utoipa::path(
	get,
	path = "/albums/genres",
	tag = "Collection",
	description = "Lists all albums in the music collection with the genres and performers of their songs, in no particular order.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::AlbumGenres>),
	)
)]
async fn get_album_genres(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::AlbumGenres>>, APIError> {
	let albums = index_manager
		.get_album_genres()
		.await
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/artists",
	tag = "Collection",
	description = "Lists all artists in the music collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::ArtistHeader>),
	)
)]
async fn get_artists(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::ArtistHeader>>, APIError> {
	let artists = index_manager
		.get_artists()
		.await
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(artists))
}

#[utoipa::path(
	get,
	path = "/artist/{name}",
	tag = "Collection",
	description = "Returns detailed information about a single artist.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Claude Frank")),
	responses(
		(status = 200, body = dto::Artist),
	)
)]
async fn get_artist(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path(name): Path<String>,
) -> Result<Json<dto::Artist>, APIError> {
	let artist = index_manager.get_artist(name).await?.into();
	Ok(Json(artist))
}

#[utoipa::path(
	get,
	path = "/album/{name}/by/{artists}",
	tag = "Collection",
	description = "Returns detailed information about a single album.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("name", example = "The Piano Sonatas"),
		("artists", example = "Claude Frank", description = "Artists the album is attributed to, separated by unicode \\u{000C} characters."),
	),
	responses(
		(status = 200, body = dto::Album),
	)
)]
async fn get_album(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path((name, artists)): Path<(String, String)>,
) -> Result<Json<dto::Album>, APIError> {
	let artists = artists
		.split(API_ARRAY_SEPARATOR)
		.map(str::to_owned)
		.collect();
	let album = index_manager.get_album(artists, name).await?.into();
	Ok(Json(album))
}

#[utoipa::path(
	post, // post because of https://github.com/whatwg/fetch/issues/551
	path = "/songs",
	tag = "Collection",
	description = "Returns detailed information about specific songs.\n\nEven though it is a read operation, this endpoint uses the `POST` method in order to facilitate usage of a request body (which is not standard for `GET` requests).",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::GetSongsBulkInput,
	responses(
		(status = 200, body = dto::GetSongsBulkOutput),
	)
)]
async fn get_songs(
	_auth: Auth,
	Visible(index_manager): Visible,
	songs: Json<dto::GetSongsBulkInput>,
) -> Result<Json<dto::GetSongsBulkOutput>, APIError> {
	let results = index_manager.get_songs(songs.0.paths.clone()).await;

	let mut output = dto::GetSongsBulkOutput::default();
	for (i, r) in results.into_iter().enumerate() {
		match r {
			Ok(s) => output.songs.push(s.into()),
			Err(_) => output.not_found.push(songs.0.paths[i].clone()),
		}
	}

	Ok(Json(output))
}

#[utoipa::path(
	post,
	path = "/song_tags",
	tag = "Collection",
	description = "Reads comments, BPM and record labels from specific songs. Songs whose tags could not be read are left out.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	request_body = dto::GetSongsBulkInput,
	responses(
		(status = 200, body = Vec<dto::SongTags>),
	)
)]
async fn get_song_tags(
	_auth: Auth,
	Visible(index_manager): Visible,
	songs: Json<dto::GetSongsBulkInput>,
) -> Result<Json<Vec<dto::SongTags>>, APIError> {
	let songs = index_manager.get_songs(songs.0.paths).await;
	let tags = tokio::task::spawn_blocking(move || {
		songs
			.into_par_iter()
			.filter_map(Result::ok)
			.filter_map(|song| {
				let tags = song_tags::read_song_tags(&song.real_path)?;
				Some(dto::SongTags {
					path: song.virtual_path,
					comment: tags.comment,
					bpm: tags.bpm,
					label: tags.label,
				})
			})
			.collect::<Vec<_>>()
	})
	.await
	.unwrap_or_default();
	Ok(Json(tags))
}

#[utoipa::path(
	get,
	path = "/albums/random",
	tag = "Collection",
	description = "Returns a random selection of albums from the collection.\n\nRe-using the same seed will return the same albums only as long as the collection does not change.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		dto::GetRandomAlbumsParameters,
	),
	responses(
		(status = 200, body = Vec<dto::AlbumHeader>),
	)
)]
async fn get_random_albums(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
	Query(options): Query<dto::GetRandomAlbumsParameters>,
) -> Result<Json<Vec<dto::AlbumHeader>>, APIError> {
	let offset = options.offset.unwrap_or(0);
	let count = options.count.unwrap_or(20);
	let albums = index_manager
		.get_random_albums(options.seed, offset, count)
		.await?
		.into_iter()
		.map(|f| f.header.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/albums/recent",
	tag = "Collection",
	description = "Returns the albums most recently added to the collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		dto::GetRecentAlbumsParameters
	),
	responses(
		(status = 200, body = Vec<dto::AlbumHeader>),
	)
)]
async fn get_recent_albums(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
	Query(options): Query<dto::GetRecentAlbumsParameters>,
) -> Result<Json<Vec<dto::AlbumHeader>>, APIError> {
	let offset = options.offset.unwrap_or(0);
	let count = options.count.unwrap_or(20);
	let albums = index_manager
		.get_recent_albums(offset, count)
		.await?
		.into_iter()
		.map(|f| f.header.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/genres",
	tag = "Collection",
	description = "Lists all music genres in the collection.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::GenreHeader>),
	)
)]
async fn get_genres(
	_auth: Auth,
	Visible(index_manager): Visible,
) -> Result<Json<Vec<dto::GenreHeader>>, APIError> {
	let genres = index_manager
		.get_genres()
		.await
		.into_iter()
		.map(|g| g.into())
		.collect();
	Ok(Json(genres))
}

#[utoipa::path(
	get,
	path = "/genre/{name}",
	tag = "Collection",
	description = "Returns detailed information about a music genre.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Classical")),
	responses(
		(status = 200, body = Vec<dto::Genre>),
	)
)]
async fn get_genre(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path(name): Path<String>,
) -> Result<Json<dto::Genre>, APIError> {
	let genre = index_manager.get_genre(name).await?.into();
	Ok(Json(genre))
}

#[utoipa::path(
	get,
	path = "/genre/{name}/albums",
	tag = "Collection",
	description = "Returns all albums associated with a music genre.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Classical")),
	responses(
		(status = 200, body = Vec<dto::AlbumHeader>),
	)
)]
async fn get_genre_albums(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path(name): Path<String>,
) -> Result<Json<Vec<dto::AlbumHeader>>, APIError> {
	let albums = index_manager
		.get_genre(name)
		.await?
		.albums
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(albums))
}

#[utoipa::path(
	get,
	path = "/genre/{name}/artists",
	tag = "Collection",
	description = "Returns all artists associated with a music genre.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Classical")),
	responses(
		(status = 200, body = Vec<dto::ArtistHeader>),
	)
)]
async fn get_genre_artists(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path(name): Path<String>,
) -> Result<Json<Vec<dto::ArtistHeader>>, APIError> {
	let artists = index_manager
		.get_genre(name)
		.await?
		.artists
		.into_iter()
		.map(|a| a.into())
		.collect();
	Ok(Json(artists))
}

#[utoipa::path(
	get,
	path = "/genre/{name}/songs",
	tag = "Collection",
	description = "Returns all songs associated with a music genre.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Classical")),
	responses(
		(status = 200, body = dto::SongList),
	)
)]
async fn get_genre_songs(
	_auth: Auth,
	Visible(index_manager): Visible,
	Path(name): Path<String>,
) -> Result<Json<dto::SongList>, APIError> {
	let songs = index_manager.get_genre(name).await?.songs;
	let song_list = dto::SongList {
		paths: songs.iter().map(|s| s.virtual_path.clone()).collect(),
		first_songs: songs
			.into_iter()
			.take(SONG_LIST_CAPACITY)
			.map(|s| s.into())
			.collect(),
	};
	Ok(Json(song_list))
}

#[utoipa::path(
	get,
	path = "/search/{*query}",
	tag = "Collection",
	description = "Returns songs matching a search query. The query syntax is documented in the search section of the Polaris web UI.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		("query", allow_reserved, example = "sonata && moonlight"),
	),
	responses(
		(status = 200, body = dto::SongList),
	)
)]
async fn get_search(
	_auth: Auth,
	_api_version: APIMajorVersion,
	Visible(index_manager): Visible,
	Path(query): Path<String>,
) -> Result<Json<dto::SongList>, APIError> {
	let paths = index_manager.search(query).await?;
	Ok(Json(make_song_list(paths, &index_manager).await))
}

#[utoipa::path(
	post,
	path = "/listening",
	tag = "User Management",
	description = "Reports what the current user is playing, and lists everyone who recently did the same. Songs that play for long enough are added to the private history of the current user. Clients should call this at least once per minute, and whenever playback starts or stops.",
	request_body = dto::ListeningReport,
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::Listener>),
	)
)]
async fn post_listening(
	auth: Auth,
	State(config_manager): State<config::Manager>,
	State(history_manager): State<history::Manager>,
	State(listeners_manager): State<listeners::Manager>,
	Json(report): Json<dto::ListeningReport>,
) -> Json<Vec<dto::Listener>> {
	const MAX_LENGTH: usize = 4096;
	let song = report.song.filter(|s| s.len() <= MAX_LENGTH);
	let client_id: String = report.client_id.chars().take(64).collect();
	history_manager
		.report(auth.get_username(), &client_id, song.as_deref())
		.await;
	let listeners = listeners_manager.report(auth.get_username(), &client_id, song);
	let display_names = config_manager.get_display_names().await;
	Json(
		listeners
			.into_iter()
			.map(|l| {
				let mut listener: dto::Listener = l.into();
				listener.display_name = display_names.get(&listener.username).cloned();
				listener
			})
			.collect(),
	)
}

#[utoipa::path(
	get,
	path = "/history",
	tag = "User Management",
	description = "Lists what the current user has listened to, most recent first. Nobody else can see this, including administrators.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(dto::GetHistoryParameters),
	responses(
		(status = 200, body = Vec<dto::Play>),
	)
)]
async fn get_history(
	auth: Auth,
	State(history_manager): State<history::Manager>,
	Query(options): Query<dto::GetHistoryParameters>,
) -> Result<impl IntoResponse, APIError> {
	const MAX_COUNT: usize = 500;
	let count = options.count.unwrap_or(100).min(MAX_COUNT);
	let plays: Vec<dto::Play> = history_manager
		.get_plays(auth.get_username(), options.before, count)
		.await?
		.into_iter()
		.map(|p| p.into())
		.collect();
	Ok(([(header::CACHE_CONTROL, "no-store")], Json(plays)))
}

#[utoipa::path(
	get,
	path = "/playlists",
	tag = "Playlists",
	description = "Lists playlists owned by the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::PlaylistHeader>),
	)
)]
async fn get_playlists(
	auth: Auth,
	State(config_manager): State<config::Manager>,
	State(playlist_manager): State<playlist::Manager>,
) -> Result<Json<Vec<dto::PlaylistHeader>>, APIError> {
	let playlists = playlist_manager.list_playlists(auth.get_username()).await?;
	Ok(Json(
		make_playlist_headers(playlists, &config_manager).await,
	))
}

#[utoipa::path(
	put,
	path = "/playlist/{name}",
	tag = "Playlists",
	description = "Creates or updates a playlist for the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Chill Jazz")),
	request_body = dto::SavePlaylistInput,
)]
async fn put_playlist(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
	Path(name): Path<String>,
	playlist: Json<dto::SavePlaylistInput>,
) -> Result<(), APIError> {
	playlist_manager
		.save_playlist(
			&name,
			auth.get_username(),
			playlist.tracks.clone(),
			playlist.is_public,
			playlist.description.clone(),
		)
		.await?;
	Ok(())
}

#[utoipa::path(
	put,
	path = "/playlist/{name}/visibility",
	tag = "Playlists",
	description = "Chooses whether a playlist owned by the current user can be seen by other users.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Chill Jazz")),
	request_body = dto::PlaylistVisibility,
)]
async fn put_playlist_visibility(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
	Path(name): Path<String>,
	visibility: Json<dto::PlaylistVisibility>,
) -> Result<(), APIError> {
	playlist_manager
		.set_playlist_visibility(&name, auth.get_username(), visibility.is_public)
		.await?;
	Ok(())
}

#[utoipa::path(
	put,
	path = "/playlist/{name}/description",
	tag = "Playlists",
	description = "Edits the description of a playlist owned by the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Chill Jazz")),
	request_body = dto::PlaylistDescription,
)]
async fn put_playlist_description(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
	Path(name): Path<String>,
	Json(input): Json<dto::PlaylistDescription>,
) -> Result<(), APIError> {
	playlist_manager
		.set_playlist_description(&name, auth.get_username(), input.description)
		.await?;
	Ok(())
}

fn make_playlist_header(
	header: playlist::PlaylistHeader,
	display_names: &HashMap<String, String>,
) -> dto::PlaylistHeader {
	let mut header: dto::PlaylistHeader = header.into();
	header.owner_display_name = display_names.get(&header.owner).cloned();
	header
}

async fn make_playlist_headers(
	headers: Vec<playlist::PlaylistHeader>,
	config_manager: &config::Manager,
) -> Vec<dto::PlaylistHeader> {
	let display_names = config_manager.get_display_names().await;
	headers
		.into_iter()
		.map(|h| make_playlist_header(h, &display_names))
		.collect()
}

#[utoipa::path(
	get,
	path = "/playlists/public",
	tag = "Playlists",
	description = "Lists public playlists from all users, including the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	responses(
		(status = 200, body = Vec<dto::PlaylistHeader>),
	)
)]
async fn get_public_playlists(
	_auth: Auth,
	State(config_manager): State<config::Manager>,
	State(playlist_manager): State<playlist::Manager>,
) -> Result<Json<Vec<dto::PlaylistHeader>>, APIError> {
	let playlists = playlist_manager.list_public_playlists().await?;
	Ok(Json(
		make_playlist_headers(playlists, &config_manager).await,
	))
}

#[utoipa::path(
	get,
	path = "/playlists/public/{owner}/{name}",
	tag = "Playlists",
	description = "Retrieves a public playlist from any user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		("owner", example = "alice"),
		("name", example = "Chill Jazz"),
	),
	responses(
		(status = 200, body = dto::Playlist),
	)
)]
async fn get_public_playlist(
	_auth: Auth,
	_api_version: APIMajorVersion,
	State(config_manager): State<config::Manager>,
	State(index_manager): State<index::Manager>,
	State(playlist_manager): State<playlist::Manager>,
	Path((owner, name)): Path<(String, String)>,
) -> Result<Json<dto::Playlist>, APIError> {
	let playlist = playlist_manager.read_public_playlist(&name, &owner).await?;
	let songs = make_song_list(playlist.songs, &index_manager).await;
	let header = make_playlist_header(playlist.header, &config_manager.get_display_names().await);
	Ok(Json(dto::Playlist { header, songs }))
}

#[utoipa::path(
	get,
	path = "/playlist/{name}",
	tag = "Playlists",
	description = "Retrieves a playlist owned by the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("Accept-Version" = Option<i32>, Header, minimum = 7, maximum = 8),
		("name", example = "Chill Jazz"),
	),
	responses(
		(status = 200, body = dto::Playlist),
	)
)]
async fn get_playlist(
	auth: Auth,
	_api_version: APIMajorVersion,
	State(config_manager): State<config::Manager>,
	State(index_manager): State<index::Manager>,
	State(playlist_manager): State<playlist::Manager>,
	Path(name): Path<String>,
) -> Result<Json<dto::Playlist>, APIError> {
	let playlist = playlist_manager
		.read_playlist(&name, auth.get_username())
		.await?;
	let songs = make_song_list(playlist.songs, &index_manager).await;
	let header = make_playlist_header(playlist.header, &config_manager.get_display_names().await);
	Ok(Json(dto::Playlist { header, songs }))
}

#[utoipa::path(
	delete,
	path = "/playlist/{name}",
	tag = "Playlists",
	description = "Deletes a playlist owned by the current user.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("name", example = "Chill Jazz")),
)]
async fn delete_playlist(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
	Path(name): Path<String>,
) -> Result<(), APIError> {
	playlist_manager
		.delete_playlist(&name, auth.get_username())
		.await?;
	Ok(())
}

#[utoipa::path(
	get,
	path = "/playlists/export",
	tag = "Playlists",
	description = "Export playlists as a zip archive of m3u files.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
)]
async fn export_playlists(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
) -> Result<(HeaderMap, Vec<u8>), APIError> {
	let user = auth.get_username();
	let body = playlist_manager.export_playlists(user).await?;

	let suffix = user
		.chars()
		.map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
		.collect::<String>();

	let filename = format!("polaris-playlists-{suffix}.zip");

	let headers = HeaderMap::from_iter([(
		header::CONTENT_DISPOSITION,
		format!(r#"attachment; filename="{filename}""#)
			.parse()
			.unwrap(),
	)]);

	Ok((headers, body))
}

#[utoipa::path(
	put,
	path = "/playlists/import",
	tag = "Playlists",
	description = "Import playlists from files. Each file can be an m3u8 playlist or a zip archive containing one or more m3u8 playlists.",
	request_body(content_type = "multipart/form-data", description = "Playlist files"),
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
)]
async fn import_playlists(
	auth: Auth,
	State(playlist_manager): State<playlist::Manager>,
	mut multipart: Multipart,
) -> Result<(), APIError> {
	let multipart_error =
		|e: MultipartError| APIError::MultipartError(e.body_text(), e.status().as_u16());

	let mut files = HashMap::new();
	while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
		let name = match field.name() {
			Some(n) => n.to_string(),
			None => continue,
		};
		let data = field.bytes().await.map_err(multipart_error)?.to_vec();
		files.insert(name.to_string(), data);
	}

	playlist_manager
		.import_playlists(auth.get_username(), files)
		.await?;

	Ok(())
}

#[utoipa::path(
	get,
	path = "/audio/{*path}",
	tag = "Media",
	description = "Serves a music file.\n\nThis endpoint supports HTTP range requests to facilitate streaming.\n\nAIFF files are losslessly converted to WAV while they are sent, because most browsers and Android devices can't play them. Set `original` to true to receive the exact content of the file instead.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("path", allow_reserved, example = "my_music/beethoven/moonlight_sonata.mp3"),
		dto::AudioOptions
	),
	responses(
		(status = 206, body = [u8]),
		(status = 200, body = [u8]),
	)
)]
async fn get_audio(
	_auth: Auth,
	State(config_manager): State<config::Manager>,
	Path(path): Path<PathBuf>,
	Query(options): Query<dto::AudioOptions>,
	range: Option<TypedHeader<Range>>,
) -> Result<Response, APIError> {
	let audio_path = config_manager.resolve_virtual_path(&path).await?;

	let Ok(mut file) = tokio::fs::File::open(&audio_path).await else {
		return Err(APIError::AudioFileIO);
	};

	let range = range.map(|TypedHeader(r)| r);

	if options.original != Some(true) && get_audio_format(&audio_path) == Some(AudioFormat::AIFF) {
		// When a file can't be converted, send it as it is.
		if let Ok(Some(wav)) = aiff::WavReader::new(&mut file).await {
			let size = wav.len();
			let body = Ranged::new(range, KnownSize::sized(wav, size));
			return Ok(([(header::CONTENT_TYPE, "audio/wav")], body).into_response());
		}
		if file.rewind().await.is_err() {
			return Err(APIError::AudioFileIO);
		}
	}

	let Ok(body) = KnownSize::file(file).await else {
		return Err(APIError::AudioFileIO);
	};

	Ok(Ranged::new(range, body).into_response())
}

#[utoipa::path(
	get,
	path = "/peaks/{*path}",
	tag = "Media",
	description = "Returns loudness values regularly sampled throughout the specified song.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(("path", allow_reserved, example = "my_music/beethoven/moonlight_sonata.mp3")),
	responses(
		(status = 200, body = [u8]),
	)
)]
async fn get_peaks(
	_auth: Auth,
	State(config_manager): State<config::Manager>,
	State(peaks_manager): State<peaks::Manager>,
	Path(path): Path<PathBuf>,
) -> Result<dto::Peaks, APIError> {
	let audio_path = config_manager.resolve_virtual_path(&path).await?;
	let peaks = peaks_manager.get_peaks(&audio_path).await?;
	Ok(peaks.interleaved)
}

#[utoipa::path(
	get,
	path = "/thumbnail/{*path}",
	tag = "Media",
	description = "Serves an image file. Valid paths can be obtained from the `.artwork` field of `Song`, `Album` and `AlbumHeader` models.\n\nThis endpoint supports HTTP range requests to facilitate streaming.",
	security(
		("auth_token" = []),
		("auth_query_param" = []),
	),
	params(
		("path", allow_reserved, example = "my_music/beethoven/sonatas.jpg"),
		dto::ThumbnailOptions
	),
	responses(
		(status = 206, body = [u8]),
		(status = 200, body = [u8]),
	)
)]
async fn get_thumbnail(
	_auth: Auth,
	State(config_manager): State<config::Manager>,
	State(thumbnails_manager): State<thumbnail::Manager>,
	Path(path): Path<PathBuf>,
	Query(options_input): Query<dto::ThumbnailOptions>,
	range: Option<TypedHeader<Range>>,
) -> Result<impl IntoResponse, APIError> {
	let options = thumbnail::Options::from(options_input);
	let image_path = config_manager.resolve_virtual_path(&path).await?;

	let thumbnail_path = thumbnails_manager
		.get_thumbnail(&image_path, &options)
		.await?;

	let Ok(file) = tokio::fs::File::open(thumbnail_path).await else {
		return Err(APIError::ThumbnailFileIO);
	};

	let Ok(body) = KnownSize::file(file).await else {
		return Err(APIError::ThumbnailFileIO);
	};

	let range = range.map(|TypedHeader(r)| r);
	// Browsers show the image they have right away. After a day, they also look for a new one in the background.
	let caching = "private, max-age=86400, stale-while-revalidate=2592000";
	Ok(([(header::CACHE_CONTROL, caching)], Ranged::new(range, body)))
}
