use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use http::{header, StatusCode};

use crate::server::dto::{self};
use crate::server::test::protocol::V8;
use crate::server::test::{constants::*, protocol, ServiceType, TestService};
use crate::test_name;

#[tokio::test]
async fn list_playlists_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::playlists();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn list_playlists_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;
	let request = protocol::playlists();
	let response = service
		.fetch_json::<_, Vec<dto::PlaylistHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn save_playlist_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let my_playlist = dto::SavePlaylistInput {
		tracks: Vec::new(),
		is_public: None,
		description: None,
	};
	let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn save_playlist_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let my_playlist = dto::SavePlaylistInput {
		tracks: Vec::new(),
		is_public: None,
		description: None,
	};
	let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn save_playlist_large() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let tracks = (0..100_000)
		.map(|_| Path::new("My Super Cool Song").to_owned())
		.collect();
	let my_playlist = dto::SavePlaylistInput {
		tracks,
		is_public: None,
		description: None,
	};
	let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn get_playlist_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::read_playlist::<V8>(TEST_PLAYLIST_NAME);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn get_playlist_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	{
		let my_playlist = dto::SavePlaylistInput {
			#[rustfmt::skip]
			tracks: vec![
				[TEST_MOUNT_NAME, "Khemmis", "Hunted", "02 - Candlelight.mp3"].iter().collect(),
				[TEST_MOUNT_NAME, "Khemmis", "Hunted", "05 - Hunted.mp3"].iter().collect(),
			],
			is_public: None,
			description: None,
		};
		let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
		let response = service.fetch(&request).await;
		assert_eq!(response.status(), StatusCode::OK);
	}

	let request = protocol::read_playlist::<V8>(TEST_PLAYLIST_NAME);
	let response = service.fetch_json::<_, dto::Playlist>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.body().songs.paths.len(), 2)
}

#[tokio::test]
async fn get_playlist_bad_name_returns_not_found() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let request = protocol::read_playlist::<V8>(TEST_PLAYLIST_NAME);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_playlist_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::delete_playlist(TEST_PLAYLIST_NAME);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn delete_playlist_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	{
		let my_playlist = dto::SavePlaylistInput {
			tracks: Vec::new(),
			is_public: None,
			description: None,
		};
		let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
		let response = service.fetch(&request).await;
		assert_eq!(response.status(), StatusCode::OK);
	}

	let request = protocol::delete_playlist(TEST_PLAYLIST_NAME);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn export_playlists_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	{
		let my_playlist = dto::SavePlaylistInput {
			#[rustfmt::skip]
			tracks: vec![
				[TEST_MOUNT_NAME, "Khemmis", "Hunted", "02 - Candlelight.mp3"].iter().collect(),
				[TEST_MOUNT_NAME, "Khemmis", "Hunted", "05 - Hunted.mp3"].iter().collect(),
			],
			is_public: None,
			description: None,
		};
		let request = protocol::save_playlist(TEST_PLAYLIST_NAME, my_playlist);
		let response = service.fetch(&request).await;
		assert_eq!(response.status(), StatusCode::OK);
	}

	let request = protocol::export_playlists();
	let response = service.fetch_bytes(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	let content_disposition = response.headers().get(header::CONTENT_DISPOSITION).unwrap();
	assert_eq!(
		content_disposition.to_str().unwrap(),
		r#"attachment; filename="polaris-playlists-test_user.zip""#
	);

	let mut expected = Vec::new();

	let reference_file = [
		"test-data",
		"playlists",
		if cfg!(target_os = "windows") {
			"export-golden-path-windows.zip"
		} else {
			"export-golden-path-unix.zip"
		},
	]
	.iter()
	.collect::<PathBuf>();

	File::open(reference_file)
		.unwrap()
		.read_to_end(&mut expected)
		.unwrap();
	assert_eq!(&expected, response.body());
}

#[tokio::test]
async fn import_playlists_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let reference_file = [
		"test-data",
		"playlists",
		if cfg!(target_os = "windows") {
			"import-golden-path-windows.zip"
		} else {
			"import-golden-path-unix.zip"
		},
	]
	.iter()
	.collect::<PathBuf>();

	let mut zip_data = vec![];
	File::open(reference_file)
		.unwrap()
		.read_to_end(&mut zip_data)
		.unwrap();
	let payload = HashMap::from_iter([("file.zip".to_owned(), zip_data)]);

	let request = protocol::import_playlists(payload);
	let (r, _) = service.send_binary(&request).await;
	assert_eq!(r.body(()).unwrap().status(), StatusCode::OK);

	let request = protocol::read_playlist::<V8>(TEST_PLAYLIST_NAME);
	let response = service.fetch_json::<_, dto::Playlist>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.body().songs.paths.len(), 2)
}

#[tokio::test]
async fn public_playlists_require_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	for request in [
		protocol::public_playlists(),
		protocol::read_public_playlist::<V8>(TEST_USERNAME, TEST_PLAYLIST_NAME),
	] {
		let response = service.fetch(&request).await;
		assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
	}
	let request = protocol::set_playlist_visibility(TEST_PLAYLIST_NAME, true);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn can_share_playlist_with_other_users() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let playlist = dto::SavePlaylistInput {
		tracks: Vec::new(),
		is_public: None,
		description: None,
	};
	let request = protocol::save_playlist(TEST_PLAYLIST_NAME, playlist);
	assert_eq!(service.fetch(&request).await.status(), StatusCode::OK);

	let list = protocol::public_playlists();
	let read = protocol::read_public_playlist::<V8>(TEST_USERNAME, TEST_PLAYLIST_NAME);

	// Private: other users can neither see nor read it
	service.login_admin().await;
	let response = service
		.fetch_json::<_, Vec<dto::PlaylistHeader>>(&list)
		.await;
	assert!(response.body().is_empty());
	assert_eq!(service.fetch(&read).await.status(), StatusCode::NOT_FOUND);

	// Only its owner can share it
	let share = protocol::set_playlist_visibility(TEST_PLAYLIST_NAME, true);
	assert_eq!(service.fetch(&share).await.status(), StatusCode::NOT_FOUND);
	service.login().await;
	assert_eq!(service.fetch(&share).await.status(), StatusCode::OK);

	// Public: other users can see and read it, but not delete it
	service.login_admin().await;
	let response = service
		.fetch_json::<_, Vec<dto::PlaylistHeader>>(&list)
		.await;
	assert_eq!(response.body().len(), 1);
	assert_eq!(response.body()[0].name, TEST_PLAYLIST_NAME);
	assert_eq!(response.body()[0].owner, TEST_USERNAME);
	assert!(response.body()[0].is_public);
	assert!(response.body()[0].created_at.is_some());
	let response = service.fetch_json::<_, dto::Playlist>(&read).await;
	assert_eq!(response.status(), StatusCode::OK);
	let delete = protocol::delete_playlist(TEST_PLAYLIST_NAME);
	assert_eq!(service.fetch(&delete).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn can_edit_playlist_description() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;

	let edit = protocol::set_playlist_description(TEST_PLAYLIST_NAME, "Rainy days");
	assert_eq!(
		service.fetch(&edit).await.status(),
		StatusCode::UNAUTHORIZED
	);

	service.login().await;
	let playlist = dto::SavePlaylistInput {
		tracks: Vec::new(),
		is_public: Some(true),
		description: Some("Sunny days".to_owned()),
	};
	let save = protocol::save_playlist(TEST_PLAYLIST_NAME, playlist);
	assert_eq!(service.fetch(&save).await.status(), StatusCode::OK);

	// Other users can read the description, but not edit it
	service.login_admin().await;
	let read = protocol::read_public_playlist::<V8>(TEST_USERNAME, TEST_PLAYLIST_NAME);
	let response = service.fetch_json::<_, dto::Playlist>(&read).await;
	assert_eq!(response.body().header.description, "Sunny days");
	assert_eq!(service.fetch(&edit).await.status(), StatusCode::NOT_FOUND);

	service.login().await;
	assert_eq!(service.fetch(&edit).await.status(), StatusCode::OK);
	let response = service.fetch_json::<_, dto::Playlist>(&read).await;
	assert_eq!(response.body().header.description, "Rainy days");
}
