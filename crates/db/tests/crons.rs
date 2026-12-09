//! Cron jobs against a live database: the claim, the advance, the record.
//!
//! Needs the same scratch Postgres as `live.rs`; without one the test reports and
//! passes so `cargo test` works on a machine that has no database.
//!
//! ```sh
//! cargo test -p lazypock-db --test crons
//! ```

use std::time::{SystemTime, UNIX_EPOCH};

use lazypock_db::crons::{self, NewCron};
use lazypock_db::migrate;
use lazypock_db::pool::{Db, DbOptions};
use serde_json::json;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

/// A migrated, empty database, or `None` when there is none to talk to.
async fn fresh() -> Option<Db> {
    let url =
        std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string());
    let db = match Db::connect(&url, &DbOptions::default()).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("skipping: no test database at {url} ({e})");
            return None;
        }
    };
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {url} ({e})");
            return None;
        }
    };
    conn.batch_execute("drop schema public cascade; create schema public;")
        .await
        .expect("wipe");
    migrate::run(&db, migrate::SYSTEM).await.expect("migrate");
    Some(db)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

fn job<'a>(name: &'a str, enabled: bool, config: &'a serde_json::Value) -> NewCron<'a> {
    NewCron {
        name,
        expression: "0 0 * * *",
        timezone: "UTC",
        enabled,
        action: "http",
        config,
        // In the past, so the claim sees it as due.
        next_run_at: Some(now() - 60),
    }
}

#[tokio::test]
async fn the_claim_the_advance_and_the_record() {
    let Some(db) = fresh().await else { return };

    // A due, enabled job is handed out once …
    let config = json!({ "url": "https://example.com/hook" });
    let nightly = crons::create(&db, &job("nightly", true, &config))
        .await
        .expect("create");
    // … and a paused one is not.
    let paused_config = json!({ "statement": "select 1" });
    let paused = crons::create(
        &db,
        &NewCron {
            action: "sql",
            ..job("paused", false, &paused_config)
        },
    )
    .await
    .expect("create");

    let claimed = crons::claim_due(&db, 10, |_| Some(now() + 3600))
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1, "only the enabled job is handed out");
    assert_eq!(claimed[0].id, nightly.id);

    let claimed_again = crons::claim_due(&db, 10, |_| Some(now() + 3600))
        .await
        .expect("second claim");
    assert!(
        claimed_again.is_empty(),
        "a claimed job is not handed out twice"
    );

    let after = crons::get(&db, &nightly.id)
        .await
        .expect("get")
        .expect("row");
    assert_ne!(
        after.next_run_at, nightly.next_run_at,
        "the claim moved it forward"
    );
    assert!(after.next_run_at.is_some());

    // Recording a run fills the outcome columns and leaves the rest alone.
    crons::record(&db, &nightly.id, "ok", 12, &None)
        .await
        .expect("record");
    let recorded = crons::get(&db, &nightly.id)
        .await
        .expect("get")
        .expect("row");
    assert_eq!(recorded.last_status.as_deref(), Some("ok"));
    assert_eq!(recorded.last_duration_ms, Some(12));
    assert!(recorded.last_run_at.is_some());
    assert_eq!(recorded.last_error, None);

    // Names stay unique, except for the job that already owns one.
    assert!(
        crons::name_taken(&db, "nightly", None)
            .await
            .expect("asked")
    );
    assert!(
        !crons::name_taken(&db, "nightly", Some(&nightly.id))
            .await
            .expect("asked")
    );
    assert!(!crons::name_taken(&db, "free", None).await.expect("asked"));

    // Deleting says whether the job existed.
    assert!(crons::delete(&db, &paused.id).await.expect("delete"));
    assert!(!crons::delete(&db, &paused.id).await.expect("delete again"));
    assert!(crons::get(&db, &paused.id).await.expect("get").is_none());
}
