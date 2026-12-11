//! `_crons`: scheduled jobs, stored.
//!
//! Only the rows live here. Reading a cron expression and running the action are
//! `lazypock_api::crons`, which is also what computes the next run and passes it
//! in — this module never parses a schedule.

use serde_json::Value;
use tokio_postgres::Row;

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use lazypock_core::Result;

/// Every column a job row carries, with timestamps rendered as RFC 3339.
const COLUMNS: &str = "id, name, expression, timezone, enabled, action, config, \
     last_status, last_error, last_duration_ms, \
     to_char(last_run_at at time zone 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as last_run_at, \
     to_char(next_run_at at time zone 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as next_run_at, \
     to_char(created at time zone 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as created, \
     to_char(updated at time zone 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') as updated";

/// One stored job, as the studio reads it.
#[derive(Clone, Debug)]
pub struct Cron {
    pub id: String,
    pub name: String,
    pub expression: String,
    pub timezone: String,
    pub enabled: bool,
    pub action: String,
    pub config: Value,
    /// `ok` or `error`; `None` before the first run.
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub last_duration_ms: Option<i32>,
    /// RFC 3339, UTC.
    pub last_run_at: Option<String>,
    /// RFC 3339, UTC; `None` when the expression has no future occurrence.
    pub next_run_at: Option<String>,
    pub created: String,
    pub updated: String,
}

fn from_row(r: &Row) -> Cron {
    Cron {
        id: r.get("id"),
        name: r.get("name"),
        expression: r.get("expression"),
        timezone: r.get("timezone"),
        enabled: r.get("enabled"),
        action: r.get("action"),
        config: r.get("config"),
        last_status: r.get("last_status"),
        last_error: r.get("last_error"),
        last_duration_ms: r.get("last_duration_ms"),
        last_run_at: r.get("last_run_at"),
        next_run_at: r.get("next_run_at"),
        created: r.get("created"),
        updated: r.get("updated"),
    }
}

/// What a create or update stores.
pub struct NewCron<'a> {
    pub name: &'a str,
    pub expression: &'a str,
    pub timezone: &'a str,
    pub enabled: bool,
    pub action: &'a str,
    pub config: &'a Value,
    /// Unix seconds of the next run; `None` leaves the job unscheduled.
    pub next_run_at: Option<i64>,
}

pub async fn list(db: &Db) -> Result<Vec<Cron>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(&format!("select {COLUMNS} from _crons order by name"), &[])
        .await
        .pg()?;
    Ok(rows.iter().map(from_row).collect())
}

pub async fn get(db: &Db, id: &str) -> Result<Option<Cron>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            &format!("select {COLUMNS} from _crons where id = $1::text"),
            &[typed!(id, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.first().map(from_row))
}

pub async fn create(db: &Db, job: &NewCron<'_>) -> Result<Cron> {
    let id = lazypock_core::id::new_id();
    let conn = db.conn().await?;
    conn.query_typed(
        "insert into _crons \
         (id, name, expression, timezone, enabled, action, config, next_run_at) \
         values ($1::text, $2::text, $3::text, $4::text, $5::bool, $6::text, $7::jsonb, \
                 to_timestamp($8::float8))",
        &[
            typed!(id, TEXT),
            typed!(job.name, TEXT),
            typed!(job.expression, TEXT),
            typed!(job.timezone, TEXT),
            typed!(job.enabled, BOOL),
            typed!(job.action, TEXT),
            typed!(job.config, JSONB),
            typed!(seconds(job.next_run_at), FLOAT8),
        ],
    )
    .await
    .pg()?;
    get(db, &id)
        .await?
        .ok_or_else(|| lazypock_core::Error::Internal("the created cron job vanished".into()))
}

pub async fn update(db: &Db, id: &str, job: &NewCron<'_>) -> Result<Option<Cron>> {
    let conn = db.conn().await?;
    let changed = conn
        .query_typed(
            "update _crons set name = $2::text, expression = $3::text, timezone = $4::text, \
                    enabled = $5::bool, action = $6::text, config = $7::jsonb, \
                    next_run_at = to_timestamp($8::float8), updated = now() \
              where id = $1::text",
            &[
                typed!(id, TEXT),
                typed!(job.name, TEXT),
                typed!(job.expression, TEXT),
                typed!(job.timezone, TEXT),
                typed!(job.enabled, BOOL),
                typed!(job.action, TEXT),
                typed!(job.config, JSONB),
                typed!(seconds(job.next_run_at), FLOAT8),
            ],
        )
        .await
        .pg()?;
    if changed.is_empty() {
        return Ok(None);
    }
    get(db, id).await
}

pub async fn delete(db: &Db, id: &str) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "delete from _crons where id = $1::text returning id",
            &[typed!(id, TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// Whether a different job already answers to this name.
pub async fn name_taken(db: &Db, name: &str, except: Option<&str>) -> Result<bool> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select 1 from _crons where name = $1::text \
             and ($2::text is null or id <> $2::text) limit 1",
            &[typed!(name, TEXT), typed!(except, TEXT)],
        )
        .await
        .pg()?;
    Ok(!rows.is_empty())
}

/// Take the jobs that are due and move their schedules forward, in one
/// transaction, before any action runs.
///
/// The row is locked `for update skip locked` while the claim is decided, so two
/// nodes never fire the same job. The claim commits before the action starts: a
/// crash between the two loses one run, which beats a job firing twice.
///
/// `next` computes the following run from the job's own expression; this module
/// does not parse schedules.
pub async fn claim_due<F>(db: &Db, limit: i64, next: F) -> Result<Vec<Cron>>
where
    F: Fn(&Cron) -> Option<i64>,
{
    let mut conn = db.conn().await?;
    let tx = conn.transaction().await.pg()?;
    let rows = tx
        .query_typed(
            &format!(
                "select {COLUMNS} from _crons where enabled and next_run_at <= now() \
                 order by next_run_at limit $1::int8 for update skip locked"
            ),
            &[typed!(limit, INT8)],
        )
        .await
        .pg()?;

    let mut claimed = Vec::with_capacity(rows.len());
    for row in &rows {
        let job = from_row(row);
        tx.query_typed(
            "update _crons set next_run_at = to_timestamp($2::float8), updated = now() \
              where id = $1::text",
            &[typed!(job.id, TEXT), typed!(seconds(next(&job)), FLOAT8)],
        )
        .await
        .pg()?;
        claimed.push(job);
    }
    tx.commit().await.pg()?;
    Ok(claimed)
}

/// Record what a finished run did.
pub async fn record(
    db: &Db,
    id: &str,
    status: &str,
    duration_ms: i32,
    error: &Option<String>,
) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "update _crons set last_run_at = now(), last_status = $2::text, \
                last_duration_ms = $3::int4, last_error = $4::text, updated = now() \
          where id = $1::text",
        &[
            typed!(id, TEXT),
            typed!(status, TEXT),
            typed!(duration_ms, INT4),
            typed!(error, TEXT),
        ],
    )
    .await
    .pg()?;
    Ok(())
}

/// Move a job's schedule past the run that just happened.
pub async fn advance(db: &Db, id: &str, next_run_at: Option<i64>) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "update _crons set next_run_at = to_timestamp($2::float8), updated = now() \
          where id = $1::text",
        &[typed!(id, TEXT), typed!(seconds(next_run_at), FLOAT8)],
    )
    .await
    .pg()?;
    Ok(())
}

/// Unix seconds as `to_timestamp` wants them; `None` stays NULL through the cast.
fn seconds(ts: Option<i64>) -> Option<f64> {
    ts.map(|s| s as f64)
}
