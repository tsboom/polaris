use std::{collections::BTreeSet, convert::Infallible};

use axum::extract::{FromRef, FromRequestParts};
use http::request::Parts;

use crate::app::index;

const HEADER: &str = "X-Hidden-Collections";

/// Access to the index, without the collections that the client asked to leave out
pub struct Visible(pub index::Manager);

impl<S> FromRequestParts<S> for Visible
where
	index::Manager: FromRef<S>,
	S: Send + Sync,
{
	type Rejection = Infallible;

	async fn from_request_parts(parts: &mut Parts, app: &S) -> Result<Self, Self::Rejection> {
		let hidden = parts
			.headers
			.get(HEADER)
			.and_then(|h| serde_json::from_slice::<BTreeSet<String>>(h.as_bytes()).ok())
			.unwrap_or_default();
		Ok(Self(index::Manager::from_ref(app).hiding(hidden)))
	}
}
