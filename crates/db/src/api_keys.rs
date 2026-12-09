//! API keys: hashed credentials for non-interactive clients.
//!
//! Stored in `_api_keys` (migration `0013`), each key kept only as a SHA-256 hex
//! digest; the raw value is returned exactly once, when it is created. A key is a
//! **scoped** identity: it is not a superuser and has no record id, so it carries
//! no superuser bypass and no `@request.auth.*`. The only reads that accept one are
//! the collection reads the SDK codegen needs.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use lazypock_core::Result;
use sha2::{Digest, Sha256};
use tokio_postgres::Row;

/// The prefix every generated key carries. A value without it is never looked up,
/// so a session token does not pay for a database round trip.
pub const PREFIX: &str = "lazypock_";

/// Bytes of entropy in a generated key.
const KEY_BYTES: usize = 32;

/// One stored key. The raw value and the digest are never part of this.
#[derive(Clone, Debug)]
pub struct ApiKey {
    pub id: String,
    /// RFC 3339, UTC.
    pub created: String,
    /// RFC 3339, UTC; `None` when the key does not expire.
    pub expires_at: Option<String>,
    pub revoked: bool,
}

/// The columns every key query selects, timestamps formatted in SQL like `_logs`.
const COLUMNS: &str = "id, \
     to_char(created at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as created, \
     to_char(expires_at at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as expires_at, \
     revoked_at is not null as revoked";

fn from_row(r: &Row) -> ApiKey {
    ApiKey {
        id: r.get(0),
        created: r.get(1),
        expires_at: r.get(2),
        revoked: r.get(3),
    }
}

/// Every key, oldest first, revoked ones included so the Studio can show history.
pub async fn list(db: &Db) -> Result<Vec<ApiKey>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            &format!("select {COLUMNS} from \"_api_keys\" order by created, id"),
            &[],
        )
        .await
        .pg()?;
    Ok(rows.iter().map(from_row).collect())
}

/// Create a key and return the raw value once, alongside its stored record.
///
/// `expires_in_days` is optional; `0` or a negative means no expiry. An insert, not
/// a read-modify-write of a list, so two creates at the same moment both survive.
pub async fn create(db: &Db, expires_in_days: Option<i64>) -> Result<(String, ApiKey)> {
    let raw = new_key();
    let id = lazypock_core::id::new_id();
    let days = expires_in_days.filter(|days| *days > 0);
    let conn = db.conn().await?;
    let row = conn
        .query_typed(
            &format!(
                "insert into \"_api_keys\" (id, hash, expires_at) \
                 values ($1::text, $2::text, \
                         case when $3::int8 is null then null \
                              else now() + $3::int8 * interval '1 day' end) \
                 returning {COLUMNS}"
            ),
            &[
                typed!(id, TEXT),
                typed!(digest(&raw), TEXT),
                typed!(days, INT8),
            ],
        )
        .await
        .pg()?
        .into_iter()
        .next()
        .ok_or_else(|| lazypock_core::Error::Internal("insert returned no key".into()))?;
    Ok((raw, from_row(&row)))
}

/// Revoke a key; returns whether one with that id exists. A revoked key is kept,
/// so the list can still show when it was created and revoked.
pub async fn revoke(db: &Db, id: &str) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "update \"_api_keys\" set revoked_at = coalesce(revoked_at, now()) \
             where id = $1::text returning id",
            &[typed!(id.to_string(), TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// Whether a presented value is an active key (not revoked, not expired).
pub async fn verify(db: &Db, presented: &str) -> Result<bool> {
    if !presented.starts_with(PREFIX) {
        return Ok(false);
    }
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select 1 from \"_api_keys\" \
             where hash = $1::text and revoked_at is null \
               and (expires_at is null or expires_at > now())",
            &[typed!(digest(presented), TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// A fresh raw key: the prefix plus 32 random bytes, hex.
fn new_key() -> String {
    let mut bytes = [0u8; KEY_BYTES];
    getrandom::fill(&mut bytes).expect("OS random number generator unavailable");
    let mut key = String::with_capacity(PREFIX.len() + KEY_BYTES * 2);
    key.push_str(PREFIX);
    for byte in bytes {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

/// The hex SHA-256 digest of a key.
fn digest(key: &str) -> String {
    Sha256::digest(key.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_are_prefixed_and_unique() {
        let keys: Vec<String> = (0..100).map(|_| new_key()).collect();
        assert!(keys.iter().all(|key| key.starts_with(PREFIX)), "prefix");
        assert!(
            keys.iter()
                .all(|key| key.len() == PREFIX.len() + KEY_BYTES * 2),
            "length"
        );
        let unique: std::collections::HashSet<&String> = keys.iter().collect();
        assert_eq!(unique.len(), keys.len(), "keys must not repeat");
    }

    #[test]
    fn the_digest_is_stable_and_hides_the_key() {
        let key = new_key();
        let hashed = digest(&key);
        assert_eq!(hashed.len(), 64, "sha-256 hex");
        assert_eq!(hashed, digest(&key), "deterministic");
        assert!(!hashed.contains(&key), "the raw key is not in the digest");
    }
}
