//! Live test: a session is an identity on every collection, not only the one that
//! minted it. A `members` token satisfies `@request.auth.id != ''` in a `notes`
//! rule, and an anonymous write of the same row is still refused.
//!
//! Needs a Postgres to play with and empties `public`, so point it at a scratch
//! database:
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test identity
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
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, Ident, Rules, SchemaStore, migrate,
};
use serde_json::{Value, json};
use tower::ServiceExt;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

fn rules(text: Value) -> Rules {
    serde_json::from_value(text).unwrap()
}

#[tokio::test]
async fn a_session_is_an_identity_on_every_collection() {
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
    let mut members = Collection::new("members", CollectionType::Auth).unwrap();
    members.fields = vec![Field::new("name", FieldType::Text).unwrap()];
    schemas.create(&members).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("members").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();

    // Any signed-in user may write a note — `members` included.
    let mut notes = Collection::new("notes", CollectionType::Base).unwrap();
    notes.fields = vec![Field::new("title", FieldType::Text).unwrap()];
    schemas.create(&notes).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("notes").unwrap(),
            &rules(json!({ "createRule": "@request.auth.id != ''" })),
        )
        .await
        .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-identity-{}", std::process::id()));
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
        schemas.clone(),
    );
    let app = router(&state.cors).with_state(state);

    // Nobody at all: the row reaches the rule and is refused there (403, the write
    // is denied rather than the record being absent).
    let anonymous = call(
        &app,
        "POST",
        "/api/collections/notes/records",
        Some(json!({ "title": "anon" })),
        None,
    )
    .await;
    assert_eq!(anonymous.status, StatusCode::FORBIDDEN);

    // A member of another auth collection.
    let signed_up = call(
        &app,
        "POST",
        "/api/collections/members/records",
        Some(json!({
            "email": "ada@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
            "name": "Ada",
        })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let signed_in = call(
        &app,
        "POST",
        "/api/collections/members/auth-with-password",
        Some(json!({ "email": "ada@example.test", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(signed_in.status, StatusCode::OK);
    let token = signed_in.body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();

    // That token is an identity on `notes`, which it was not minted for.
    let written = call(
        &app,
        "POST",
        "/api/collections/notes/records",
        Some(json!({ "title": "hello" })),
        Some(&token),
    )
    .await;
    assert_eq!(written.status, StatusCode::OK);
    assert_eq!(written.body["data"]["title"], json!("hello"));

    std::fs::remove_dir_all(&dir).ok();
}

struct Answer {
    status: StatusCode,
    body: Value,
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> Answer {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    Answer {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}
