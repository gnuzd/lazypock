//! The private API: what a superuser device (the studio) calls.
//!
//! JSON in the same envelope as the public API. Enrollment takes a one-time
//! setup token; every later call carries a short-lived bearer token obtained by
//! signing a nonce:
//!
//! 1. `POST /admin/auth/enroll` — `{setup_token, public_key, device_name}` once,
//!    with the public key in hex (32 bytes) and the setup token from the server's
//!    start-up log. The server keeps the key and spends the token.
//! 2. `POST /admin/auth/nonce` — `{device_id}` → `{nonce, expires_at}`.
//! 3. `POST /admin/auth/token` — `{device_id, nonce, url, timestamp, signature}`
//!    → `{token, expires_at}`. `signature` is the Ed25519 signature, hex (64
//!    bytes), over `nonce\nurl\ntimestamp` (`auth::signed_message`); `timestamp`
//!    is Unix seconds and must be within a minute of the server.
//! 4. Every other call sends `Authorization: Bearer <token>` for 15 minutes.
//!
//! `POST /admin/devices/invite` mints another one-time setup token, so an
//! enrolled device can add a second one.

mod auth;
mod collections;
mod devices;
mod health;

use crate::{
    error::ApiResult,
    state::AppState,
};
use lazypock_core::Error;
use axum::{
    Router,
    http::{HeaderMap, header::AUTHORIZATION},
};

type Config = fn(Router<AppState>) -> Router<AppState>;
const CONFIGS: &[Config] = &[
    health::config,
    auth::config,
    devices::config,
    collections::config,
];

pub fn config(r: Router<AppState>) -> Router<AppState> {
    CONFIGS.iter().fold(r, |r, f| f(r))
}

/// The bearer token from `Authorization`, or 401.
fn bearer(headers: &HeaderMap) -> ApiResult<String> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
        .ok_or_else(|| Error::Unauthorized("a bearer token is required".into()).into())
}
