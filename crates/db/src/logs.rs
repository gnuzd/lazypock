//! Request logs: the `_logs` table the API middleware writes and the Studio reads.
//!
//! One row per handled `/api/*` request. The retention lives in `_settings` under
//! [`KEY`], next to the other configuration rows.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use crate::settings;
use lazypock_core::Result;
use serde_json::json;
use tokio_postgres::Row;

/// The `_settings` row holding `{"days": 7|null}`.
pub const KEY: &str = "logs";

/// One finished request, ready to insert.
#[derive(Clone, Debug)]
pub struct NewLog {
    pub method: String,
    pub path: String,
    pub status: i32,
    pub duration_ms: f64,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub collection: Option<String>,
}

/// One stored row, as the Studio reads it.
#[derive(Clone, Debug)]
pub struct LogRow {
    pub id: i64,
    pub method: String,
    pub path: String,
    pub status: i32,
    pub duration_ms: f64,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub collection: Option<String>,
    /// RFC 3339, UTC.
    pub created: String,
    /// RFC 3339, UTC. Logs are append-only; equals `created` unless something bumps it.
    pub updated: String,
}

/// A page of logs, newest first.
#[derive(Clone, Debug)]
pub struct LogPage {
    pub page: u32,
    pub per_page: u32,
    pub total_items: i64,
    pub items: Vec<LogRow>,
}

pub async fn insert(db: &Db, entry: &NewLog) -> Result<()> {
    let client = db.conn().await?;
    client
        .query_typed(
            "insert into \"_logs\" (method, path, status, duration_ms, ip, user_agent, referer, collection) \
             values ($1::text, $2::text, $3::int4, $4::float8, $5::text, $6::text, $7::text, $8::text)",
            &[
                typed!(entry.method, TEXT),
                typed!(entry.path, TEXT),
                typed!(entry.status, INT4),
                typed!(entry.duration_ms, FLOAT8),
                typed!(entry.ip, TEXT),
                typed!(entry.user_agent, TEXT),
                typed!(entry.referer, TEXT),
                typed!(entry.collection, TEXT),
            ],
        )
        .await
        .pg()?;
    Ok(())
}

const COLUMNS: &str = concat!(
    "id, coalesce(method, ''), coalesce(path, ''), coalesce(status, 0), ",
    "coalesce(duration_ms, 0), ip, user_agent, referer, collection, ",
    "to_char(created at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), ",
    "to_char(updated at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
);

fn from_row(r: &Row) -> LogRow {
    LogRow {
        id: r.get(0),
        method: r.get(1),
        path: r.get(2),
        status: r.get(3),
        duration_ms: r.get(4),
        ip: r.get(5),
        user_agent: r.get(6),
        referer: r.get(7),
        collection: r.get(8),
        created: r.get(9),
        updated: r.get(10),
    }
}

pub async fn list(db: &Db, page: u32, per_page: u32) -> Result<LogPage> {
    let page = page.max(1);
    let per_page = per_page.clamp(1, 200);
    let client = db.conn().await?;

    let total: i64 = client
        .query_typed("select count(*) from \"_logs\"", &[])
        .await
        .pg()?
        .first()
        .map(|row| row.get(0))
        .unwrap_or(0);

    let offset = (page as i64 - 1) * per_page as i64;
    let rows = client
        .query_typed(
            &format!(
                "select {COLUMNS} from \"_logs\" order by created desc, id desc \
                 limit $1::int8 offset $2::int8"
            ),
            &[typed!(per_page as i64, INT8), typed!(offset, INT8)],
        )
        .await
        .pg()?;

    Ok(LogPage {
        page,
        per_page,
        total_items: total,
        items: rows.iter().map(from_row).collect(),
    })
}

pub async fn clear(db: &Db) -> Result<u64> {
    let client = db.conn().await?;
    let rows = client
        .query_typed("delete from \"_logs\" returning 1", &[])
        .await
        .pg()?;
    Ok(rows.len() as u64)
}

/// The configured retention in days, or `None` when auto-clean is off.
pub async fn retention(db: &Db) -> Result<Option<i64>> {
    let value = settings::get(db, KEY).await?;
    Ok(value.and_then(|value| {
        value
            .get("days")
            .and_then(serde_json::Value::as_i64)
            .filter(|days| *days > 0)
    }))
}

/// `None`, `0` and negative values all mean "off".
pub async fn set_retention(db: &Db, days: Option<i64>) -> Result<()> {
    let days = days.filter(|days| *days > 0);
    settings::put(db, KEY, &json!({ "days": days })).await
}

/// Delete entries older than `days`. `None` deletes nothing.
pub async fn purge(db: &Db, days: Option<i64>) -> Result<u64> {
    let Some(days) = days.filter(|days| *days > 0) else {
        return Ok(0);
    };
    let client = db.conn().await?;
    let rows = client
        .query_typed(
            "delete from \"_logs\" where created < now() - make_interval(days => $1::int4) returning 1",
            &[typed!(days as i32, INT4)],
        )
        .await
        .pg()?;
    Ok(rows.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_yields_a_positive_day_count_or_nothing() {
        // The filter the readers apply to the stored JSON, without a database.
        let days = |value: serde_json::Value| {
            value
                .get("days")
                .and_then(serde_json::Value::as_i64)
                .filter(|days| *days > 0)
        };
        assert_eq!(days(json!({ "days": 7 })), Some(7));
        assert_eq!(days(json!({ "days": 0 })), None);
        assert_eq!(days(json!({ "days": -1 })), None);
        assert_eq!(days(json!({ "days": null })), None);
        assert_eq!(days(json!({})), None);
    }
}
