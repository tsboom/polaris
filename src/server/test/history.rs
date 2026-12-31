use std::path::PathBuf;

use http::{header, StatusCode};

use crate::server::dto;
use crate::server::test::{constants::*, protocol, ServiceType, TestService};
use crate::test_name;

#[tokio::test]
async fn history_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	let response = service.fetch(&protocol::history(None, None)).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn users_only_see_their_own_history() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	let song: PathBuf = [TEST_MOUNT_NAME, "Khemmis", "Hunted", "02 - Candlelight.mp3"]
		.iter()
		.collect();
	service.add_play(TEST_USERNAME, &song, 1000).await;

	service.login().await;
	let response = service
		.fetch_json::<_, Vec<dto::Play>>(&protocol::history(None, None))
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
	assert_eq!(
		response.into_body(),
		vec![dto::Play {
			path: song,
			played_at: 1000,
		}]
	);
	let response = service
		.fetch_json::<_, Vec<dto::Play>>(&protocol::history(Some(1000), Some(10)))
		.await;
	assert!(response.into_body().is_empty());

	// Not even administrators can see what others listened to
	service.login_admin().await;
	let response = service
		.fetch_json::<_, Vec<dto::Play>>(&protocol::history(None, None))
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	assert!(response.into_body().is_empty());
}

#[tokio::test]
async fn new_users_do_not_get_the_history_of_deleted_ones() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service
		.add_play(TEST_USERNAME, &PathBuf::from("a.mp3"), 1000)
		.await;

	service.login_admin().await;
	let response = service.fetch(&protocol::delete_user(TEST_USERNAME)).await;
	assert_eq!(response.status(), StatusCode::OK);
	let request = protocol::create_user(dto::NewUser {
		name: TEST_USERNAME.into(),
		password: TEST_PASSWORD.into(),
		admin: false,
	});
	assert_eq!(service.fetch(&request).await.status(), StatusCode::OK);

	service.login().await;
	let response = service
		.fetch_json::<_, Vec<dto::Play>>(&protocol::history(None, None))
		.await;
	assert!(response.into_body().is_empty());
}
