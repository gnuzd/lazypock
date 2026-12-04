//! The payloads of the admin API, one per answer's `data`.

use serde::{Deserialize, Serialize};

/// `GET /admin/health`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Health {
    pub version: String,
    /// Whether the server has any device enrolled.
    pub configured: bool,
}

/// The answer to enrolling this device.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Device {
    pub device_id: String,
    pub device_name: String,
}

/// `POST /admin/auth/nonce`: what to sign.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Nonce {
    pub nonce: String,
    pub expires_at: u64,
}

/// `POST /admin/auth/token`: the short session.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Session {
    pub token: String,
    pub expires_at: u64,
}

/// What the device signs a nonce with, and what the server checks.
#[derive(Clone, Debug, Serialize)]
pub struct SessionRequest {
    pub device_id: String,
    pub nonce: String,
    pub url: String,
    pub timestamp: u64,
    pub signature: String,
}

/// The bytes the signature covers: the nonce, the url, then the time, each on
/// its own line. Keep in step with `crates/api/src/auth.rs`'s `signed_message`:
/// the two sides only agree if this string matches byte for byte.
pub fn signed_message(nonce: &str, url: &str, timestamp: u64) -> String {
    format!("{nonce}\n{url}\n{timestamp}")
}

/// One field of a collection, as `GET /api/collections` returns it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub required: bool,
    /// `id`, `created` or `updated`: the engine provides it.
    #[serde(default)]
    pub system: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Collection {
    pub name: String,
    pub fields: Vec<Field>,
}

/// `GET /api/collections`: one page of the list.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CollectionList {
    pub items: Vec<Collection>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Log {
    pub at_ms: u64,
    pub level: String,
    pub method: String,
    pub path: String,
    pub status: u32,
    pub duration_ms: u32,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct LogList {
    pub logs: Vec<Log>,
}
