use http::StatusCode;

use crate::server::dto;
use crate::server::test::{constants::*, protocol, ServiceType, TestService};
use crate::test_name;

const NEW_PASSWORD: &str = "quiet-harbor-7";

#[tokio::test]
async fn account_requires_auth() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;

	let response = service.fetch(&protocol::account()).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
	let response = service.fetch(&protocol::set_display_name("Bob")).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
	let request = protocol::change_password(TEST_PASSWORD, NEW_PASSWORD);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn users_can_set_their_display_name() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let response = service.fetch(&protocol::set_display_name("Bob")).await;
	assert_eq!(response.status(), StatusCode::OK);

	let response = service
		.fetch_json::<_, dto::Account>(&protocol::account())
		.await;
	assert_eq!(
		response.into_body(),
		dto::Account {
			username: TEST_USERNAME.into(),
			display_name: Some("Bob".into()),
		}
	);

	let response = service
		.fetch_json::<_, Vec<dto::Listener>>(&protocol::listening("tab", None))
		.await;
	assert_eq!(response.body()[0].username, TEST_USERNAME);
	assert_eq!(response.body()[0].display_name, Some("Bob".into()));
}

#[tokio::test]
async fn display_names_cannot_impersonate() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;
	let request = protocol::set_display_name(TEST_USERNAME_ADMIN);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn users_can_change_their_password() {
	let mut service = ServiceType::new(&test_name!()).await;
	service.complete_initial_setup().await;
	service.login().await;

	let request = protocol::change_password("not the password", NEW_PASSWORD);
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::FORBIDDEN);

	let request = protocol::change_password(TEST_PASSWORD, "secret");
	let response = service.fetch(&request).await;
	assert_eq!(response.status(), StatusCode::BAD_REQUEST);

	let request = protocol::change_password(TEST_PASSWORD, NEW_PASSWORD);
	let response = service.fetch_json::<_, dto::Authorization>(&request).await;
	assert_eq!(response.status(), StatusCode::OK);
	let authorization = response.into_body();
	assert!(!authorization.is_admin);

	// The old token stops working, unlike the new one
	let response = service.fetch(&protocol::account()).await;
	assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
	service.set_authorization(Some(authorization));
	let response = service.fetch(&protocol::account()).await;
	assert_eq!(response.status(), StatusCode::OK);
}
