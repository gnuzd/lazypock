//! Plugin bundles and their host-mediated scoped storage.
//!
//! Bundle verification (manifest parsing, signature, sha256) belongs to
//! `lazypock-plugins` / the admin API. This module only persists already
//! verified bytes and exposes plugin-scoped KV/settings/secrets. Secrets passed
//! here are expected to be encrypted by the caller; plaintext never belongs in
//! `_plugin_secrets`.

use lazypock_core::Result;
use tokio_postgres::Row;

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;

#[derive(Clone, Debug)]
pub struct PluginRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: i32,
    pub manifest: String,
    pub wasm: Vec<u8>,
    pub sha256: String,
    pub signature: Option<Vec<u8>>,
    pub enabled: bool,
}

pub struct NewPlugin<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub version: &'a str,
    pub api: i32,
    pub manifest: &'a str,
    pub wasm: &'a [u8],
    pub sha256: &'a str,
    pub signature: Option<&'a [u8]>,
}

fn from_row(r: &Row) -> PluginRecord {
    PluginRecord {
        id: r.get("id"),
        name: r.get("name"),
        version: r.get("version"),
        api: r.get("api"),
        manifest: r.get("manifest"),
        wasm: r.get("wasm"),
        sha256: r.get("sha256"),
        signature: r.get("signature"),
        enabled: r.get("enabled"),
    }
}

pub async fn get_plugin(db: &Db, id: &str) -> Result<Option<PluginRecord>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select id, name, version, api, manifest, wasm, sha256, signature, enabled \
             from _plugins where id = $1::text",
            &[typed!(id, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(from_row))
}

/// Install or replace a verified plugin bundle. Replacing resets `enabled` to
/// false so a new build must be explicitly enabled after review.
pub async fn upsert_plugin(db: &Db, plugin: &NewPlugin<'_>) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "insert into _plugins (id, name, version, api, manifest, wasm, sha256, signature, enabled) \
         values ($1::text, $2::text, $3::text, $4::int4, $5::text, $6::bytea, $7::text, $8::bytea, false) \
         on conflict (id) do update set \
             name = excluded.name, version = excluded.version, api = excluded.api, \
             manifest = excluded.manifest, wasm = excluded.wasm, sha256 = excluded.sha256, \
             signature = excluded.signature, enabled = false, updated = now()",
        &[
            typed!(plugin.id, TEXT),
            typed!(plugin.name, TEXT),
            typed!(plugin.version, TEXT),
            typed!(plugin.api, INT4),
            typed!(plugin.manifest, TEXT),
            typed!(plugin.wasm, BYTEA),
            typed!(plugin.sha256, TEXT),
            typed!(plugin.signature, BYTEA),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

pub async fn set_plugin_enabled(db: &Db, id: &str, enabled: bool) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "update _plugins set enabled = $2::bool, updated = now() \
             where id = $1::text returning id",
            &[typed!(id, TEXT), typed!(enabled, BOOL)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

pub async fn delete_plugin(db: &Db, id: &str) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "delete from _plugins where id = $1::text returning id",
            &[typed!(id, TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

pub async fn kv_get(db: &Db, plugin_id: &str, key: &str) -> Result<Option<Vec<u8>>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select value from _plugin_kv where plugin_id = $1::text and key = $2::text",
            &[typed!(plugin_id, TEXT), typed!(key, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get("value")))
}

pub async fn kv_set(db: &Db, plugin_id: &str, key: &str, value: &[u8]) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "insert into _plugin_kv (plugin_id, key, value) values ($1::text, $2::text, $3::bytea) \
         on conflict (plugin_id, key) do update set value = excluded.value, updated = now()",
        &[
            typed!(plugin_id, TEXT),
            typed!(key, TEXT),
            typed!(value, BYTEA),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

pub async fn kv_delete(db: &Db, plugin_id: &str, key: &str) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "delete from _plugin_kv where plugin_id = $1::text and key = $2::text",
        &[typed!(plugin_id, TEXT), typed!(key, TEXT)],
    )
    .await
    .pg()?;
    Ok(())
}

pub async fn setting_get(db: &Db, plugin_id: &str, key: &str) -> Result<Option<String>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select value from _plugin_settings where plugin_id = $1::text and key = $2::text",
            &[typed!(plugin_id, TEXT), typed!(key, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get("value")))
}

pub async fn setting_set(db: &Db, plugin_id: &str, key: &str, value: &str) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "insert into _plugin_settings (plugin_id, key, value) values ($1::text, $2::text, $3::text) \
         on conflict (plugin_id, key) do update set value = excluded.value, updated = now()",
        &[
            typed!(plugin_id, TEXT),
            typed!(key, TEXT),
            typed!(value, TEXT),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

/// Returns the encrypted secret blob, never decrypting it in the database layer.
pub async fn secret_get_encrypted(db: &Db, plugin_id: &str, key: &str) -> Result<Option<Vec<u8>>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select value_enc from _plugin_secrets where plugin_id = $1::text and key = $2::text",
            &[typed!(plugin_id, TEXT), typed!(key, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get("value_enc")))
}

pub async fn secret_set_encrypted(
    db: &Db,
    plugin_id: &str,
    key: &str,
    value_enc: &[u8],
) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "insert into _plugin_secrets (plugin_id, key, value_enc) values ($1::text, $2::text, $3::bytea) \
         on conflict (plugin_id, key) do update set value_enc = excluded.value_enc, updated = now()",
        &[
            typed!(plugin_id, TEXT),
            typed!(key, TEXT),
            typed!(value_enc, BYTEA),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

pub async fn secret_delete(db: &Db, plugin_id: &str, key: &str) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "delete from _plugin_secrets where plugin_id = $1::text and key = $2::text",
        &[typed!(plugin_id, TEXT), typed!(key, TEXT)],
    )
    .await
    .pg()?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: i32,
    pub manifest: String,
    pub sha256: String,
    pub enabled: bool,
}

/// Metadata for every installed plugin, without loading wasm bytes.
pub async fn list_plugins(db: &Db) -> Result<Vec<PluginSummary>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select id, name, version, api, manifest, sha256, enabled \
             from _plugins order by id",
            &[],
        )
        .await
        .pg()?;
    Ok(rows
        .iter()
        .map(|r| PluginSummary {
            id: r.get("id"),
            name: r.get("name"),
            version: r.get("version"),
            api: r.get("api"),
            manifest: r.get("manifest"),
            sha256: r.get("sha256"),
            enabled: r.get("enabled"),
        })
        .collect())
}
