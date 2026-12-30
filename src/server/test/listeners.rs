use http::StatusCode;

use crate::server::dto;
use crate::server::test::{constants::*, protocol, ServiceType, TestService};
use crate::test_name;

#[tokio::test]
async fn listening_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	let response = service.fetch(&protocol::listening("tab", None)).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn lists_what_other_users_are_playing() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;

	service.login().await;
	let request = protocol::listening("tab", Some("collection/song.mp3"));
	assert_eq!(service.fetch(&request).await.status(), StatusCode::OK);

	service.login_admin().await;
	let response = service
		.fetch_json::<_, Vec<dto::Listener>>(&protocol::listening("tab", None))
		.await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(
		response.into_body(),
		vec![
			dto::Listener {
				username: TEST_USERNAME_ADMIN.into(),
				display_name: None,
				song: None,
			},
			dto::Listener {
				username: TEST_USERNAME.into(),
				display_name: None,
				song: Some("collection/song.mp3".into()),
			},
		]
	);
}
