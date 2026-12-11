//! `_external_auths` and `_auth_origins`: the two tables migration `0011` created
//! for OAuth2. One maps a provider identity to a record, the other carries a
//! pending flow (PKCE verifier, provider, app origin) between the two requests.
//!
//! Everything runs as the schema owner: no request role may read either table.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use lazypock_core::Result;
use serde_json::Value;

/// How long a started flow may take to come back. Long enough for a login and a
/// consent screen, short enough that abandoned states do not pile up.
const FLOW_TTL_SECS: i64 = 10 * 60;

/// Remember a started flow under the hash of its `state`.
pub async fn start_flow(
    db: &Db,
    collection_id: &str,
    fingerprint: &str,
    data: &Value,
) -> Result<()> {
    let conn = db.conn().await?;
    let id = lazypock_core::id::new_id();
    conn.query_typed(
        "insert into _auth_origins (id, collection_ref, fingerprint, data) \
         values ($1::text, $2::text, $3::text, $4::jsonb) \
         on conflict (collection_ref, fingerprint) do update \
             set data = excluded.data, updated = now()",
        &[
            typed!(id, TEXT),
            typed!(collection_id, TEXT),
            typed!(fingerprint, TEXT),
            typed!(data, JSONB),
        ],
    )
    .await
    .pg()?;
    // A mint is rare enough to sweep abandoned flows here.
    conn.query_typed(
        "delete from _auth_origins where created < now() - $1::bigint * interval '1 second'",
        &[typed!(FLOW_TTL_SECS, INT8)],
    )
    .await
    .pg()?;
    Ok(())
}

/// Spend a flow: the callback names only the `state` it was given, which is 256
/// random bits, so the hash finds it across collections. `None` when it is unknown
/// or too old.
pub async fn take_flow(db: &Db, fingerprint: &str) -> Result<Option<(String, Value)>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "delete from _auth_origins \
             where fingerprint = $1::text \
               and created > now() - $2::bigint * interval '1 second' \
             returning collection_ref, data",
            &[typed!(fingerprint, TEXT), typed!(FLOW_TTL_SECS, INT8)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| (r.get(0), r.get(1))))
}

/// The record this provider identity already signs in to.
pub async fn linked(
    db: &Db,
    collection_id: &str,
    provider: &str,
    provider_id: &str,
) -> Result<Option<String>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select user_id from _external_auths \
             where collection = $1::text and provider = $2::text and provider_id = $3::text",
            &[
                typed!(collection_id, TEXT),
                typed!(provider, TEXT),
                typed!(provider_id, TEXT),
            ],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get(0)))
}

/// Link a provider identity to a record. Two callbacks racing to link the same
/// identity both land here; the unique index keeps one row.
pub async fn link(
    db: &Db,
    collection_id: &str,
    provider: &str,
    provider_id: &str,
    user_id: &str,
) -> Result<()> {
    let conn = db.conn().await?;
    let id = lazypock_core::id::new_id();
    conn.query_typed(
        "insert into _external_auths (id, collection, provider, provider_id, user_id) \
         values ($1::text, $2::text, $3::text, $4::text, $5::text) \
         on conflict (collection, provider, provider_id) do update \
             set user_id = excluded.user_id, updated = now()",
        &[
            typed!(id, TEXT),
            typed!(collection_id, TEXT),
            typed!(provider, TEXT),
            typed!(provider_id, TEXT),
            typed!(user_id, TEXT),
        ],
    )
    .await
    .pg()?;
    Ok(())
}
