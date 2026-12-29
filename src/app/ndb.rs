use std::{
	ops::Deref,
	path::Path,
	sync::{Arc, LazyLock},
};

use native_db::{Database, Models};

use crate::app::{playlist, Error};

static MODELS: LazyLock<Models> = LazyLock::new(|| {
	let mut models = Models::new();
	models.define::<playlist::v1::PlaylistModel>().unwrap();
	models.define::<playlist::v2::PlaylistModel>().unwrap();
	models.define::<playlist::v3::PlaylistModel>().unwrap();
	models
});

#[derive(Clone)]
pub struct Manager {
	database: Arc<Database<'static>>,
}

impl Manager {
	pub fn new(directory: &Path) -> Result<Self, Error> {
		std::fs::create_dir_all(directory).map_err(|e| Error::Io(directory.to_owned(), e))?;
		let path = directory.join("polaris.ndb");
		let database = native_db::Builder::new()
			.create(&MODELS, path)
			.map_err(|e| Error::NativeDatabaseCreation(Box::new(e)))?;
		migrate(&database).map_err(|e| Error::NativeDatabase(Box::new(e)))?;
		let database = Arc::new(database);
		Ok(Self { database })
	}
}

fn migrate(database: &Database) -> Result<(), native_db::db_type::Error> {
	let transaction = database.rw_transaction()?;
	transaction.migrate::<playlist::PlaylistModel>()?;
	transaction.commit()
}

impl Deref for Manager {
	type Target = Database<'static>;

	fn deref(&self) -> &Self::Target {
		self.database.as_ref()
	}
}
