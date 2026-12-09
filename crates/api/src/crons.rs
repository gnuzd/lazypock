//! Cron jobs: what a job may be, when it runs next, and what a run does.
//!
//! The rows are `lazypock_db::crons`; the ticker that fires them lives in the
//! server binary. A manual run and a scheduled one both go through [`run_now`] and
//! [`run_due`], which record the same columns, so the two paths cannot drift.

use std::str::FromStr;
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;
use croner::Cron;
use serde_json::Value;

use lazypock_core::{Error, Result};
use lazypock_db::crons::{self, Cron as Row, NewCron};

use crate::state::AppState;

/// How many due jobs one tick may fire, so a backlog does not run unbounded.
pub const BATCH: i64 = 20;

/// A cron HTTP request may not hang the ticker.
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// The actions a job can take, as the table's check constraint has them.
const ACTIONS: [&str; 3] = ["http", "sql", "hook"];

/// What the studio sends when it saves a job. Every field is the form's value, so
/// there is no merge to get wrong.
#[derive(Debug, Default)]
pub struct Input {
    pub name: String,
    pub expression: String,
    pub timezone: String,
    pub enabled: bool,
    pub action: String,
    pub config: Value,
}

/// A validated job, with the next run already computed.
struct Prepared {
    name: String,
    expression: String,
    timezone: String,
    enabled: bool,
    action: String,
    config: Value,
    next_run_at: Option<i64>,
}

impl Prepared {
    fn row<'a>(&'a self) -> NewCron<'a> {
        NewCron {
            name: &self.name,
            expression: &self.expression,
            timezone: &self.timezone,
            enabled: self.enabled,
            action: &self.action,
            config: &self.config,
            next_run_at: self.next_run_at,
        }
    }
}

/// Refuse a job that would not run, or would run and do nothing, before it is
/// stored.
fn prepare(input: Input) -> Result<Prepared> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::Validation("a job needs a name".into()));
    }
    let expression = input.expression.trim().to_string();
    if expression.is_empty() {
        return Err(Error::Validation("a job needs an expression".into()));
    }
    let timezone = {
        let tz = input.timezone.trim();
        if tz.is_empty() {
            "UTC".to_string()
        } else {
            tz.to_string()
        }
    };
    let action = if input.action.trim().is_empty() {
        "http".to_string()
    } else {
        input.action.trim().to_string()
    };
    validate_action(&action, &input.config)?;

    let next_run_at = next_run(&expression, &timezone)?
        .ok_or_else(|| Error::Validation("the expression has no next occurrence".into()))?;

    Ok(Prepared {
        name,
        expression,
        timezone,
        enabled: input.enabled,
        action,
        config: input.config,
        next_run_at: Some(next_run_at.timestamp()),
    })
}

/// Check the action is one this server runs, and that its settings can drive it.
fn validate_action(action: &str, config: &Value) -> Result<()> {
    let text = |key: &str| config.get(key).and_then(Value::as_str).unwrap_or("");
    match action {
        "http" if text("url").trim().is_empty() => {
            Err(Error::Validation("an http job needs a `url`".into()))
        }
        "sql" if text("statement").trim().is_empty() => {
            Err(Error::Validation("a sql job needs a `statement`".into()))
        }
        "hook" if text("event").trim().is_empty() => {
            Err(Error::Validation("a hook job needs an `event`".into()))
        }
        "http" | "sql" | "hook" => Ok(()),
        other => Err(Error::Validation(format!(
            "unknown action {other:?}; expected one of {}",
            ACTIONS.join(", ")
        ))),
    }
}

/// The next occurrence of an expression in a timezone.
fn next_run(expression: &str, timezone: &str) -> Result<Option<DateTime<Tz>>> {
    let cron =
        Cron::from_str(expression).map_err(|e| Error::Validation(format!("expression: {e}")))?;
    let tz: Tz = timezone
        .parse()
        .map_err(|_| Error::Validation(format!("unknown timezone {timezone:?}")))?;
    let now = tz.from_utc_datetime(&Utc::now().naive_utc());
    cron.find_next_occurrence(&now, false)
        .map(Some)
        .map_err(|e| Error::Validation(format!("cannot schedule the expression: {e}")))
}

/// The next `count` runs, for the editor's live preview.
pub fn next_runs(expression: &str, timezone: &str, count: usize) -> Result<Vec<String>> {
    let cron = Cron::from_str(expression.trim())
        .map_err(|e| Error::Validation(format!("expression: {e}")))?;
    let tz: Tz = timezone
        .trim()
        .parse()
        .map_err(|_| Error::Validation(format!("unknown timezone {timezone:?}")))?;
    let mut cursor = tz.from_utc_datetime(&Utc::now().naive_utc());
    let mut runs = Vec::with_capacity(count);
    for _ in 0..count {
        cursor = cron
            .find_next_occurrence(&cursor, false)
            .map_err(|e| Error::Validation(format!("cannot schedule the expression: {e}")))?;
        runs.push(cursor.to_rfc3339_opts(SecondsFormat::Secs, true));
    }
    Ok(runs)
}

pub async fn create(state: &AppState, input: Input) -> Result<Row> {
    let prepared = prepare(input)?;
    if crons::name_taken(&state.db, &prepared.name, None).await? {
        return Err(Error::Conflict(format!(
            "a job named {:?} already exists",
            prepared.name
        )));
    }
    crons::create(&state.db, &prepared.row()).await
}

pub async fn update(state: &AppState, id: &str, input: Input) -> Result<Row> {
    let prepared = prepare(input)?;
    if crons::name_taken(&state.db, &prepared.name, Some(id)).await? {
        return Err(Error::Conflict(format!(
            "a job named {:?} already exists",
            prepared.name
        )));
    }
    crons::update(&state.db, id, &prepared.row())
        .await?
        .ok_or_else(|| not_found(id))
}

pub async fn delete(state: &AppState, id: &str) -> Result<()> {
    if crons::delete(&state.db, id).await? {
        Ok(())
    } else {
        Err(not_found(id))
    }
}

pub async fn get(state: &AppState, id: &str) -> Result<Row> {
    crons::get(&state.db, id)
        .await?
        .ok_or_else(|| not_found(id))
}

pub async fn list(state: &AppState) -> Result<Vec<Row>> {
    crons::list(&state.db).await
}

/// Run one job now, then move its schedule forward exactly as a scheduled run
/// would. Returns the row as it is after the run.
pub async fn run_now(state: &AppState, id: &str) -> Result<Row> {
    let job = get(state, id).await?;
    let started = Instant::now();
    let (status, error) = execute(state, &job).await;
    let duration_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;

    crons::advance(
        &state.db,
        &job.id,
        next_run(&job.expression, &job.timezone)
            .ok()
            .flatten()
            .map(|t| t.timestamp()),
    )
    .await?;
    crons::record(&state.db, &job.id, &status, duration_ms, &error).await?;
    tracing::info!(cron = %job.name, status, "cron job run");
    get(state, id).await
}

/// Fire every job whose `next_run_at` has arrived; returns how many ran.
pub async fn run_due(state: &AppState, limit: i64) -> Result<usize> {
    let due = crons::claim_due(&state.db, limit, |job| {
        next_run(&job.expression, &job.timezone)
            .ok()
            .flatten()
            .map(|t| t.timestamp())
    })
    .await?;

    for job in &due {
        let started = Instant::now();
        let (status, error) = execute(state, job).await;
        let duration_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
        crons::record(&state.db, &job.id, &status, duration_ms, &error).await?;
        tracing::info!(cron = %job.name, status, "cron job fired on schedule");
    }
    Ok(due.len())
}

/// Do what the job says. A failed run is a result to record, not an error to
/// return, so the outcome always lands in `last_status`/`last_error`.
async fn execute(state: &AppState, job: &Row) -> (String, Option<String>) {
    match job.action.as_str() {
        "sql" => {
            let statement = job
                .config
                .get("statement")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match state.db.conn().await {
                Ok(conn) => match conn.batch_execute(statement).await {
                    Ok(()) => ("ok".to_string(), None),
                    // The driver's own message is only "db error"; `pg_error` keeps
                    // the detail an operator needs in `last_error`.
                    Err(e) => (
                        "error".to_string(),
                        Some(lazypock_db::error::pg_error(e).to_string()),
                    ),
                },
                Err(e) => ("error".to_string(), Some(e.to_string())),
            }
        }
        "http" => {
            let url = job
                .config
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let method = job
                .config
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or("GET");
            let body = job.config.get("body").and_then(Value::as_str);

            let client = match reqwest::Client::builder().timeout(HTTP_TIMEOUT).build() {
                Ok(client) => client,
                Err(e) => return ("error".to_string(), Some(e.to_string())),
            };
            let mut request = match reqwest::Method::from_bytes(method.as_bytes()) {
                Ok(method) => client.request(method, url),
                Err(_) => {
                    return (
                        "error".to_string(),
                        Some(format!("unknown HTTP method {method:?}")),
                    );
                }
            };
            if let Some(body) = body {
                request = request.body(body.to_string());
            }
            match request.send().await {
                Ok(response) if response.status().is_success() => ("ok".to_string(), None),
                Ok(response) => (
                    "error".to_string(),
                    Some(format!("the request returned HTTP {}", response.status())),
                ),
                Err(e) => ("error".to_string(), Some(e.to_string())),
            }
        }
        // Hooks have no runtime yet (README: "Not implemented yet: … hooks"), so
        // the run is recorded as failed instead of silently doing nothing.
        "hook" => (
            "error".to_string(),
            Some("hooks are not implemented yet, nothing was run".to_string()),
        ),
        other => (
            "error".to_string(),
            Some(format!("unknown action {other:?}, nothing was run")),
        ),
    }
}

fn not_found(id: &str) -> Error {
    Error::NotFound(format!("no cron job with id {id:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_valid_expression_yields_five_future_runs() {
        let runs = next_runs("0 0 * * *", "UTC", 5).expect("valid");
        assert_eq!(runs.len(), 5);
        for run in &runs {
            assert!(DateTime::parse_from_rfc3339(run).is_ok(), "{run}");
        }
    }

    #[test]
    fn an_unknown_timezone_is_refused_by_name() {
        let e = next_runs("0 0 * * *", "Mars/Olympus", 1).expect_err("unknown");
        assert!(e.to_string().contains("Mars/Olympus"), "{e}");
    }

    #[test]
    fn a_malformed_expression_is_refused() {
        assert!(next_runs("not a cron", "UTC", 1).is_err());
        assert!(next_runs("", "UTC", 1).is_err());
    }

    #[test]
    fn a_timezone_changes_the_wall_clock_result() {
        // Midnight in New York is not midnight UTC, so the runs differ.
        let utc = next_runs("0 0 * * *", "UTC", 1).expect("utc");
        let ny = next_runs("0 0 * * *", "America/New_York", 1).expect("ny");
        assert_ne!(utc, ny);
    }

    #[test]
    fn the_action_set_matches_what_this_server_runs() {
        assert!(validate_action("http", &json!({ "url": "https://example.com" })).is_ok());
        assert!(validate_action("sql", &json!({ "statement": "select 1" })).is_ok());
        assert!(validate_action("hook", &json!({ "event": "record.create" })).is_ok());
        assert!(validate_action("hook", &json!({})).is_err());
        assert!(validate_action("http", &json!({})).is_err());
    }

    #[test]
    fn a_job_is_refused_without_a_name_or_expression() {
        let job = Input {
            expression: "0 0 * * *".into(),
            action: "sql".into(),
            config: json!({"statement": "select 1"}),
            ..Default::default()
        };
        assert!(prepare(job).is_err());
        let job = Input {
            name: "nightly".into(),
            action: "sql".into(),
            config: json!({"statement": "select 1"}),
            ..Default::default()
        };
        assert!(prepare(job).is_err());
    }
}
