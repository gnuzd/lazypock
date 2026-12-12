//! Who is calling the API.
//!
//! Two kinds of caller, and they never overlap:
//! - [`Superuser`]: the enrolled studio device, a short-lived bearer token obtained by
//!   signing a nonce (see [`crate::device`]). Never a cookie, never an end user.
//! - [`Caller`]: an end user of an auth collection, or nobody. A session token is
//!   looked up in `_sessions`, the record is read as the owner, and the visible
//!   columns become the `@request.auth.*` claims the rules speak about.
//!
//! A user token presented for a collection it was not minted for is no identity
//! there — [`Caller::context`] decides that per request, because the route knows which
//! collection it is serving.

use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::request::Parts;
use serde_json::Value;

use lazypock_core::Error;
use lazypock_db::api_keys;
use lazypock_db::auth as db_auth;
use lazypock_db::records;
use lazypock_db::{Collection, RequestContext};

use crate::auth::{max_days, session, ttl as session_ttl};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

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

/// A caller who may read every collection's definition: the enrolled studio device,
/// or a valid API key.
///
/// An API key is a *scoped* credential — it reads the schema (all the SDK generator
/// needs) and nothing else. It is not a superuser and carries no record identity.
pub struct SchemaReader;

impl FromRequestParts<AppState> for SchemaReader {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let presented = bearer(&parts.headers).or_else(|| query_param(&parts.uri, "api_key"));
        let Some(token) = presented else {
            return Err(
                Error::Unauthorized("a bearer token or an api_key is required".into()).into(),
            );
        };
        // Only a value carrying the key prefix is looked up, so a device token never
        // pays for a key query.
        if token.starts_with(api_keys::PREFIX) {
            if api_keys::verify(&state.db, &token).await? {
                return Ok(SchemaReader);
            }
            return Err(Error::Unauthorized("the API key is invalid or revoked".into()).into());
        }
        state.auth.verify_session(&token)?;
        Ok(SchemaReader)
    }
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

/// `?api_key=…`. Generated keys are hex, so no percent-decoding is needed.
fn query_param(uri: &axum::http::Uri, name: &str) -> Option<String> {
    uri.query()?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name && !value.is_empty()).then(|| value.to_owned())
    })
}

/// A signed-in end user.
#[derive(Debug, Clone)]
pub struct User {
    /// The auth collection the token was minted for.
    pub collection: Arc<Collection>,
    pub id: String,
    pub email: String,
    /// The record as the owner sees it: the source of `@request.auth.*`.
    pub record: Value,
    pub claims: String,
    /// The presented token's hash, so the handler can revoke or rotate *this* session.
    pub token_hash: String,
}

impl User {
    fn context(&self) -> RequestContext {
        RequestContext::authenticated(
            self.id.clone(),
            self.email.clone(),
            self.collection.id.clone(),
            self.collection.name.as_str(),
        )
        .with_auth_claims(self.claims.clone())
    }
}

/// The caller of a record-level request: an end user, or nobody.
#[derive(Debug, Clone)]
pub enum Caller {
    Anonymous,
    User(User),
}

impl Caller {
    /// The context for a request. A signed-in end user is an identity on every
    /// collection, as in PocketBase: `@request.auth.*` is that user, and each
    /// collection's rules decide what the identity may do there. The rules are the
    /// only gate — nothing narrows an identity by the collection it was minted for.
    pub fn context(&self) -> RequestContext {
        match self {
            Caller::Anonymous => RequestContext::anonymous(),
            Caller::User(u) => u.context(),
        }
    }

    /// [`Caller::context`] plus the device id that caused the write, so realtime
    /// can skip that device's own stream.
    pub fn context_with_connection_id(&self, connection_id: &str) -> RequestContext {
        self.context().with_connection_id(connection_id)
    }

    pub fn user(&self) -> Option<&User> {
        match self {
            Caller::User(u) => Some(u),
            Caller::Anonymous => None,
        }
    }
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(presented) = session::credentials(&parts.headers) else {
            return Ok(Caller::Anonymous);
        };
        // A cookie is sent by the browser on its own, so a write has to prove the
        // request came from a page we served. A bearer token is proof by itself.
        if presented.from_cookie
            && session::is_write(&parts.method)
            && !session::origin_allowed(&parts.headers, &state.config.auth)
        {
            return Err(
                Error::Forbidden("this origin may not write with a session cookie".into()).into(),
            );
        }
        session_of(state, &presented.token).await
    }
}

/// The `X-Connection-Id` header, if the client supplied one.
pub fn connection_id(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-connection-id")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// A token that is dead because it was rotated out is a replay, not an expiry: the
/// family is burned, unless the rotation is inside the grace window (two tabs
/// refreshing at once). Every failure here is quiet — the caller gets the same 401.
async fn reject_replayed(state: &AppState, hash: &str) -> ApiResult<()> {
    let Some(replayed) = db_auth::replayed(&state.db, hash, db_auth::REPLAY_GRACE_SECS).await?
    else {
        return Ok(());
    };
    tracing::warn!(
        family = %replayed.family_id,
        ip = replayed.ip.as_deref().unwrap_or(""),
        user_agent = replayed.user_agent.as_deref().unwrap_or(""),
        "a rotated session token was replayed; revoking the family"
    );
    let conn = state.db.conn().await?;
    db_auth::revoke_family(&**conn, &replayed.family_id).await?;
    Ok(())
}

/// Resolve a raw session token to its user; a stale token is a 401, not an anonymous
/// request, so the client knows to drop it. Using a session renews it (see
/// [`lazypock_db::auth::touch_session`]), so only an idle user ever signs in again.
pub async fn session_of(state: &AppState, token: &str) -> ApiResult<Caller> {
    let hash = session::hash(token);
    let max_days = max_days(&state.config.auth);
    let Some(row) = db_auth::session(&state.db, &hash, max_days).await? else {
        reject_replayed(state, &hash).await?;
        return Err(Error::Unauthorized("the session has expired; sign in again".into()).into());
    };
    db_auth::touch_session(&state.db, &hash, session_ttl(&state.config.auth), max_days).await?;
    let collection = state.schemas.get(&row.collection).ok_or_else(|| {
        Error::Unauthorized("the auth collection this session belongs to is gone".into())
    })?;
    if !collection.ty.is_auth() {
        return Err(Error::Unauthorized("this collection has no end users".into()).into());
    }
    let conn = state.db.conn().await?;
    let record = records::view(&**conn, &collection, &row.record_id)
        .await?
        .ok_or_else(|| Error::Unauthorized("this account no longer exists".into()))?;

    Ok(Caller::User(User {
        id: row.record_id.clone(),
        email: record
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        claims: record.to_string(),
        record,
        token_hash: session::hash(token),
        collection,
    }))
}
