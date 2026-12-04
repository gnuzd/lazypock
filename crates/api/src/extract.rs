//! Who is calling the admin API.
//!
//! The only role today is the enrolled superuser device (the studio): a
//! short-lived bearer token obtained by signing a nonce (see [`crate::auth`]).
//! A record-level caller — anonymous or a logged-in user of an auth collection
//! — has no path in yet; when it lands, it goes here next to [`Superuser`].

use crate::error::ApiError;
use crate::state::AppState;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use lazypock_core::Error;

/// A verified superuser session. `0` is the id of the device that signed in.
#[derive(Debug, Clone)]
pub struct Superuser(pub String);

impl FromRequestParts<AppState> for Superuser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| Error::Unauthorized("a bearer token is required".into()))?;
        Ok(Superuser(state.auth.verify_session(token)?))
    }
}
