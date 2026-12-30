use crate::app::{auth, Error};

use super::storage;
use super::Config;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct User {
	pub name: String,
	/// Shown to other people instead of the name
	pub display_name: Option<String>,
	pub admin: Option<bool>,
	pub initial_password: Option<String>,
	pub hashed_password: String,
}

impl User {
	pub fn is_admin(&self) -> bool {
		self.admin == Some(true)
	}
}

impl TryFrom<storage::User> for User {
	type Error = Error;

	fn try_from(user: storage::User) -> Result<Self, Self::Error> {
		let hashed_password = match (&user.initial_password, &user.hashed_password) {
			(_, Some(p)) => p.clone(),
			(Some(p), None) => auth::hash_password(p)?,
			(None, None) => return Err(Error::EmptyPassword),
		};

		Ok(Self {
			name: user.name,
			display_name: user.display_name,
			admin: user.admin,
			initial_password: user.initial_password,
			hashed_password,
		})
	}
}

impl From<User> for storage::User {
	fn from(user: User) -> Self {
		Self {
			name: user.name,
			display_name: user.display_name,
			admin: user.admin,
			initial_password: user.initial_password,
			hashed_password: Some(user.hashed_password),
		}
	}
}

impl Config {
	pub fn set_users(&mut self, users: Vec<storage::User>) -> Result<(), Error> {
		let mut new_users = Vec::new();
		for user in users {
			let user = <storage::User as TryInto<User>>::try_into(user)?;
			new_users.push(user);
		}
		new_users.dedup_by(|a, b| a.name == b.name);
		self.users = new_users;
		Ok(())
	}

	pub fn create_user(
		&mut self,
		username: &str,
		password: &str,
		admin: bool,
	) -> Result<(), Error> {
		if username.is_empty() {
			return Err(Error::EmptyUsername);
		}

		if self.exists(username) {
			return Err(Error::DuplicateUsername);
		}

		let password_hash = auth::hash_password(password)?;

		self.users.push(User {
			name: username.to_owned(),
			display_name: None,
			admin: Some(admin),
			initial_password: None,
			hashed_password: password_hash,
		});

		Ok(())
	}

	pub fn exists(&self, username: &str) -> bool {
		self.users.iter().any(|u| u.name == username)
	}

	pub fn get_user(&self, username: &str) -> Option<&User> {
		self.users.iter().find(|u| u.name == username)
	}

	pub fn get_user_mut(&mut self, username: &str) -> Option<&mut User> {
		self.users.iter_mut().find(|u| u.name == username)
	}

	pub fn authenticate(
		&self,
		auth_token: &auth::Token,
		scope: auth::Scope,
		auth_secret: &auth::Secret,
	) -> Result<auth::Authorization, Error> {
		let authorization = auth::decode_auth_token(auth_token, scope, auth_secret)?;
		let Some(user) = self.get_user(&authorization.username) else {
			return Err(Error::IncorrectUsername);
		};
		if authorization.generation != auth::checksum(&user.hashed_password) {
			Err(Error::InvalidatedAuthToken)
		} else {
			Ok(authorization)
		}
	}

	pub fn login(
		&self,
		username: &str,
		password: &str,
		auth_secret: &auth::Secret,
	) -> Result<auth::Token, Error> {
		let user = self.get_user(username).ok_or(Error::IncorrectUsername)?;
		if auth::verify_password(&user.hashed_password, password) {
			let authorization = auth::Authorization {
				username: username.to_owned(),
				scope: auth::Scope::PolarisAuth,
				generation: auth::checksum(&user.hashed_password),
			};
			auth::generate_auth_token(&authorization, auth_secret)
		} else {
			Err(Error::IncorrectPassword)
		}
	}

	pub fn set_is_admin(&mut self, username: &str, is_admin: bool) -> Result<(), Error> {
		let user = self.get_user_mut(username).ok_or(Error::UserNotFound)?;
		user.admin = Some(is_admin);
		Ok(())
	}

	pub fn set_password(&mut self, username: &str, password: &str) -> Result<(), Error> {
		let user = self.get_user_mut(username).ok_or(Error::UserNotFound)?;
		user.hashed_password = auth::hash_password(password)?;
		Ok(())
	}

	/// An empty name removes the display name
	pub fn set_display_name(&mut self, username: &str, display_name: &str) -> Result<(), Error> {
		const MAX_LENGTH: usize = 40;

		let display_name = display_name.trim();
		if display_name.chars().count() > MAX_LENGTH || display_name.chars().any(char::is_control) {
			return Err(Error::InvalidDisplayName);
		}

		// Nobody can pass for someone else
		let lowercase = display_name.to_lowercase();
		let is_taken = self.users.iter().any(|u| {
			u.name != username
				&& (u.name.to_lowercase() == lowercase
					|| u.display_name.as_ref().map(|n| n.to_lowercase()).as_ref()
						== Some(&lowercase))
		});
		if is_taken {
			return Err(Error::DuplicateDisplayName);
		}

		let user = self.get_user_mut(username).ok_or(Error::UserNotFound)?;
		user.display_name = match display_name {
			"" => None,
			n if n == username => None,
			n => Some(n.to_owned()),
		};
		Ok(())
	}

	pub fn delete_user(&mut self, username: &str) {
		self.users.retain(|u| u.name != username);
	}
}

#[cfg(test)]
mod test {
	use crate::app::test;
	use crate::test_name;

	use super::*;

	const TEST_USERNAME: &str = "Walter";
	const TEST_PASSWORD: &str = "super_secret!";

	#[test]
	fn adds_password_hashes() {
		let user_in = storage::User {
			name: TEST_USERNAME.to_owned(),
			initial_password: Some(TEST_PASSWORD.to_owned()),
			..Default::default()
		};

		let user: User = user_in.try_into().unwrap();

		let user_out: storage::User = user.into();

		assert_eq!(user_out.name, TEST_USERNAME);
		assert_eq!(user_out.initial_password, Some(TEST_PASSWORD.to_owned()));
		assert!(user_out.hashed_password.is_some());
	}

	#[test]
	fn preserves_password_hashes() {
		let user_in = storage::User {
			name: TEST_USERNAME.to_owned(),
			hashed_password: Some("hash".to_owned()),
			..Default::default()
		};
		let user: User = user_in.clone().try_into().unwrap();
		let user_out: storage::User = user.into();
		assert_eq!(user_out, user_in);
	}

	#[tokio::test]
	async fn create_delete_user_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();
		assert!(ctx.config_manager.get_user(TEST_USERNAME).await.is_ok());

		ctx.config_manager.delete_user(TEST_USERNAME).await.unwrap();
		assert!(ctx.config_manager.get_user(TEST_USERNAME).await.is_err());
	}

	#[tokio::test]
	async fn cannot_create_user_with_blank_username() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let result = ctx.config_manager.create_user("", TEST_PASSWORD, false);
		assert!(matches!(result.await.unwrap_err(), Error::EmptyUsername));
	}

	#[tokio::test]
	async fn cannot_create_user_with_blank_password() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let result = ctx.config_manager.create_user(TEST_USERNAME, "", false);
		assert!(matches!(result.await.unwrap_err(), Error::EmptyPassword));
	}

	#[tokio::test]
	async fn cannot_create_duplicate_user() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let result = ctx
			.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false);
		assert!(result.await.is_ok());

		let result = ctx
			.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false);
		assert!(matches!(
			result.await.unwrap_err(),
			Error::DuplicateUsername
		));
	}

	#[tokio::test]
	async fn login_rejects_bad_password() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let result = ctx.config_manager.login(TEST_USERNAME, "not the password");
		assert!(matches!(
			result.await.unwrap_err(),
			Error::IncorrectPassword
		));
	}

	#[tokio::test]
	async fn login_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let result = ctx.config_manager.login(TEST_USERNAME, TEST_PASSWORD);
		assert!(result.await.is_ok());
	}

	#[tokio::test]
	async fn password_change_invalidates_token() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let token = ctx
			.config_manager
			.login(TEST_USERNAME, TEST_PASSWORD)
			.await
			.unwrap();

		ctx.config_manager
			.set_password(TEST_USERNAME, "new_password")
			.await
			.unwrap();

		assert!(ctx
			.config_manager
			.authenticate(&token, auth::Scope::PolarisAuth)
			.await
			.is_err())
	}

	#[tokio::test]
	async fn authenticate_rejects_bad_token() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let fake_token = auth::Token("fake token".to_owned());
		assert!(ctx
			.config_manager
			.authenticate(&fake_token, auth::Scope::PolarisAuth)
			.await
			.is_err())
	}

	#[tokio::test]
	async fn authenticate_golden_path() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;

		ctx.config_manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let token = ctx
			.config_manager
			.login(TEST_USERNAME, TEST_PASSWORD)
			.await
			.unwrap();

		let authorization = ctx
			.config_manager
			.authenticate(&token, auth::Scope::PolarisAuth)
			.await
			.unwrap();

		assert_eq!(&authorization.username, TEST_USERNAME);
		assert_eq!(authorization.scope, auth::Scope::PolarisAuth);
	}

	#[tokio::test]
	async fn can_change_own_password() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let manager = &ctx.config_manager;
		manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		let result = manager.change_password(TEST_USERNAME, "wrong", "quiet-harbor-7");
		assert!(matches!(
			result.await.unwrap_err(),
			Error::IncorrectCurrentPassword
		));

		let result = manager.change_password(TEST_USERNAME, TEST_PASSWORD, "secret");
		assert!(matches!(result.await.unwrap_err(), Error::WeakPassword));
		assert!(manager.login(TEST_USERNAME, TEST_PASSWORD).await.is_ok());

		manager
			.change_password(TEST_USERNAME, TEST_PASSWORD, "quiet-harbor-7")
			.await
			.unwrap();
		assert!(manager.login(TEST_USERNAME, TEST_PASSWORD).await.is_err());
		assert!(manager.login(TEST_USERNAME, "quiet-harbor-7").await.is_ok());
	}

	#[tokio::test]
	async fn can_set_and_remove_display_name() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let manager = &ctx.config_manager;
		manager
			.create_user(TEST_USERNAME, TEST_PASSWORD, false)
			.await
			.unwrap();

		manager
			.set_display_name(TEST_USERNAME, " Walter W. ")
			.await
			.unwrap();
		let user = manager.get_user(TEST_USERNAME).await.unwrap();
		assert_eq!(user.display_name.as_deref(), Some("Walter W."));
		assert!(manager.login(TEST_USERNAME, TEST_PASSWORD).await.is_ok());

		manager.set_display_name(TEST_USERNAME, "").await.unwrap();
		let user = manager.get_user(TEST_USERNAME).await.unwrap();
		assert_eq!(user.display_name, None);
	}

	#[tokio::test]
	async fn rejects_bad_display_names() {
		let ctx = test::ContextBuilder::new(test_name!()).build().await;
		let manager = &ctx.config_manager;
		for name in [TEST_USERNAME, "Jesse"] {
			manager
				.create_user(name, TEST_PASSWORD, false)
				.await
				.unwrap();
		}
		manager.set_display_name("Jesse", "Captain").await.unwrap();

		for name in ["jesse", "CAPTAIN"] {
			let result = manager.set_display_name(TEST_USERNAME, name).await;
			assert!(matches!(result.unwrap_err(), Error::DuplicateDisplayName));
		}
		for name in ["a\nb".to_owned(), "a".repeat(41)] {
			let result = manager.set_display_name(TEST_USERNAME, &name).await;
			assert!(matches!(result.unwrap_err(), Error::InvalidDisplayName));
		}
	}
}
