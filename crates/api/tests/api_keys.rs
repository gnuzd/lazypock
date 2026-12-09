//! Live test for `GET /api/collections` and the API key that opens it: a key
//! reads the schema and nothing else, and a revoked or unknown key reads nothing.
//!
//! Needs a Postgres to play with and empties `public`, so point it at a scratch
//! database:
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test api_keys
//! ```
//!
//! Without a reachable database the test reports and passes, so `cargo test`
//! still works on a machine that has no Postgres.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use lazypock_api::device::Auth;
use lazypock_api::{AppState, router};
use lazypock_core::Config;
use lazypock_core::log::{LogFormat, LogLevel};
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::{Collection, CollectionType, Ident, RequestContext, Rules, SchemaStore, api_keys, migrate, records};
use serde_json::{Value, json};
use tower::ServiceExt;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

async fn call(app: &Router, path: &str, bearer: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder().method("GET").uri(path);
    if let Some(token) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn names(body: &Value) -> Vec<String> {
    body.as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn an_api_key_reads_the_schema_until_it_is_revoked() {
    let db = match Db::connect(&url(), &DbOptions::default()).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    conn.batch_execute("drop schema public cascade; create schema public;")
        .await
        .unwrap();
    drop(conn);
    migrate::run(&db, migrate::SYSTEM).await.unwrap();

    let schemas = SchemaStore::new(db.clone());
    let notes = Collection::new("notes", CollectionType::Base).unwrap();
    let notes = schemas.create(&notes).await.unwrap();
    // Only a signed-in end user sees these; a key is not one.
    schemas
        .set_rules(
            &Ident::new("notes").unwrap(),
            &serde_json::from_value::<Rules>(json!({ "listRule": "@request.auth.id != ''" }))
                .unwrap(),
        )
        .await
        .unwrap();
    records::create_as(
        &db,
        &notes,
        &RequestContext::owner(),
        &json!({}),
        &[],
    )
    .await
    .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let state = AppState::new(
        Config {
            listen_addr: "127.0.0.1:0".parse().unwrap(),
            grpc_addr: "127.0.0.1:0".parse().unwrap(),
            database_url: url(),
            pool_size: 4,
            state_file: dir.join("devices.json"),
            files_dir: dir.join("files"),
            log_level: LogLevel::Warn,
            log_format: LogFormat::Text,
            auth: Default::default(),
        },
        Auth::load(dir.join("devices.json")).unwrap(),
        db.clone(),
        schemas,
    );
    let app = router(&state.config).with_state(state);

    // No credential: the schema stays private.
    assert_eq!(call(&app, "/api/collections", None).await.0, StatusCode::UNAUTHORIZED);

    let (raw, key) = api_keys::create(&db, Some(7)).await.unwrap();
    assert!(raw.starts_with(api_keys::PREFIX));

    let (status, body) = call(&app, "/api/collections", Some(&raw)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(names(&body), vec!["notes".to_string()]);

    // The SDK generator may put the key in the query string instead of a header.
    let (status, body) = call(&app, &format!("/api/collections?api_key={raw}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(names(&body), vec!["notes".to_string()]);

    // A key reads the schema only: to records it is nobody, so the rules decide.
    let (status, body) = call(&app, "/api/collections/notes/records", Some(&raw)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["totalItems"], json!(0));

    // An unknown key is refused without touching the database.
    let (status, _) = call(&app, "/api/collections", Some("lazypock_nope")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Revoked means revoked, even for a key that was valid a moment ago.
    assert!(api_keys::revoke(&db, &key.id).await.unwrap());
    let (status, _) = call(&app, "/api/collections", Some(&raw)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}