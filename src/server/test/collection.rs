use std::path::PathBuf;

use http::StatusCode;

use crate::{
	server::{
		dto,
		test::{
			add_trailing_slash,
			constants::TEST_MOUNT_NAME,
			protocol::{self, V8},
			ServiceType, TestService,
		},
	},
	test_name,
};

#[tokio::test]
async fn random_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::random::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn random_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::random::<V8>();
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 3);
}

#[tokio::test]
async fn random_with_trailing_slash() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let mut request = protocol::random::<V8>();
	add_trailing_slash(&mut request);
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 3);
}

#[tokio::test]
async fn recent_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::recent::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn recent_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::recent::<V8>();
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 3);
}

#[tokio::test]
async fn recent_with_trailing_slash() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let mut request = protocol::recent::<V8>();
	add_trailing_slash(&mut request);
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 3);
}

#[tokio::test]
async fn long_albums_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::long_albums::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn long_albums_leaves_out_short_albums() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::long_albums::<V8>();
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	assert!(response.body().is_empty());
}

#[tokio::test]
async fn mixes_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::mixes::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn mixes_leaves_out_short_songs() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::mixes::<V8>();
	let response = service.fetch_json::<_, dto::Mixes>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert!(response.body().songs.paths.is_empty());
}

#[tokio::test]
async fn num_albums_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::num_albums::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let response = service.fetch_json::<_, usize>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(*response.body(), 3);
}

#[tokio::test]
async fn album_genres_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::album_genres::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let response = service
		.fetch_json::<_, Vec<dto::AlbumGenres>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.body().len(), 3);
	assert!(response.body().iter().any(|a| !a.genres.is_empty()));
}

#[tokio::test]
async fn song_tags_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	let path: PathBuf = [TEST_MOUNT_NAME, "Khemmis", "Hunted", "02 - Candlelight.mp3"]
		.iter()
		.collect();
	let request = protocol::song_tags(dto::GetSongsBulkInput {
		paths: vec![path.clone(), PathBuf::from("Missing.mp3")],
	});
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let response = service.fetch_json::<_, Vec<dto::SongTags>>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.body().len(), 1);
	assert_eq!(response.body()[0].path, path);
}

#[tokio::test]
async fn genres_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::genres::<V8>();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn genres_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::genres::<V8>();
	let response = service
		.fetch_json::<_, Vec<dto::GenreHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 4);
}

#[tokio::test]
async fn genre_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::genre::<V8>("Metal");
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn genre_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::genre::<V8>("Metal");
	let response = service.fetch_json::<_, dto::Genre>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	let genre = response.body();
	assert_eq!(genre.header.name, "Metal");
}

#[tokio::test]
async fn genre_albums_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::genre_albums::<V8>("Metal");
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn genre_albums_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::genre_albums::<V8>("Metal");
	let response = service
		.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 1);
}

#[tokio::test]
async fn genre_artists_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::genre_artists::<V8>("Metal");
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn genre_artists_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::genre_artists::<V8>("Metal");
	let response = service
		.fetch_json::<_, Vec<dto::ArtistHeader>>(&request)
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	let entries = response.body();
	assert_eq!(entries.len(), 1);
}

#[tokio::test]
async fn genre_songs_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let request = protocol::genre_songs::<V8>("Metal");
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn genre_songs_golden_path() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	let request = protocol::genre_songs::<V8>("Metal");
	let response = service.fetch_json::<_, dto::SongList>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	let song_list = response.body();
	assert_eq!(song_list.paths.len(), 5);
}

#[tokio::test]
async fn lists_collections() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	let request = protocol::collections();
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

	service.login().await;
	let response = service.fetch_json::<_, Vec<String>>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.body(), &[TEST_MOUNT_NAME]);
}

#[tokio::test]
async fn can_hide_collections() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login_admin().await;
	service.index().await;
	service.login().await;

	for (hidden, num_albums) in [
		(format!("[\"{TEST_MOUNT_NAME}\"]"), 0),
		("[\"Something else\"]".to_owned(), 3),
		("not JSON".to_owned(), 3),
	] {
		let mut request = protocol::random::<V8>();
		request
			.headers_mut()
			.insert("x-hidden-collections", hidden.parse().unwrap());
		let response = service
			.fetch_json::<_, Vec<dto::AlbumHeader>>(&request)
			.await;
		assert_eq!(response.status(), StatusCode::OK);
		assert_eq!(response.body().len(), num_albums);
	}
}
