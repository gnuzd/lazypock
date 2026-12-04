//! End to end, over HTTP: enroll a device with the setup token, sign a nonce,
//! and reach an authenticated route with the session token.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use ed25519_dalek::{Signer, SigningKey};
use lazypock_api::{AppState, auth::Auth, router};
use lazypock_core::{
    Config,
    log::{LogFormat, LogLevel},
};
use lazypock_db::{Db, DbOptions, SchemaStore, migrate};
use serde_json::{Value, json};
use tower::ServiceExt;

const TEST_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

/// A pool that is never checked out: these routes do not touch the database.
/// (`Db::connect` only builds the pool; `Db::from_config` is what probes.)
async fn offline_db() -> Db {
    Db::connect("postgresql://lazypock@127.0.0.1:1/unused", &DbOptions::default())
        .await
        .expect("a pool can be built for an unreachable database")
}

fn app_and_token(db: Db) -> (Router, String, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("lazypock-http-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let config = Config {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        state_file: path.clone(),
        database_url: db.url().to_owned(),
        pool_size: 1,
        log_level: LogLevel::Info,
        log_format: LogFormat::Text,
    };
    let auth = Auth::load(config.state_file.clone()).unwrap();
    let token = auth.setup_token().expect("a bootstrap token");
    let schemas = SchemaStore::new(db.clone());
    (
        router().with_state(AppState::new(config, auth, db, schemas)),
        token,
        path,
    )
}

/// Enrol a device, sign a nonce and return a live session token.
async fn enrol_and_sign_in(app: &Router, setup_token: &str) -> String {
    let url = "https://lazypock.test";
    let key = SigningKey::generate(&mut rand_core::OsRng);
    let public = hex::encode(key.verifying_key().to_bytes());

    let (status, body) = post(
        app,
        "/admin/auth/enroll",
        json!({ "setup_token": setup_token, "public_key": public, "device_name": "studio" }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let device_id = body["data"]["device_id"].as_str().unwrap().to_owned();

    let (_, body) = post(app, "/admin/auth/nonce", json!({ "device_id": device_id }), None).await;
    let nonce = body["data"]["nonce"].as_str().unwrap().to_owned();
    let at = now_secs();
    let signature = hex::encode(
        key.sign(lazypock_api::auth::signed_message(&nonce, url, at).as_bytes())
            .to_bytes(),
    );
    let (status, body) = post(
        app,
        "/admin/auth/token",
        json!({ "device_id": device_id, "nonce": nonce, "url": url, "timestamp": at, "signature": signature }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["token"].as_str().unwrap().to_owned()
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    body: Value,
    bearer: Option<&str>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = bearer {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::from(body.to_string())).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json)
}

async fn post(app: &Router, uri: &str, body: Value, bearer: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = bearer {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::from(body.to_string())).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

#[tokio::test]
async fn a_device_enrolls_signs_a_nonce_and_calls_a_private_route() {
    let (app, setup_token, state_file) = app_and_token(offline_db().await);
    let url = "https://lazypock.test";
    let key = SigningKey::generate(&mut rand_core::OsRng);
    let public = hex::encode(key.verifying_key().to_bytes());

    // Before enrollment the server is not configured.
    let (_, body) = get(&app, "/admin/health").await;
    assert_eq!(body["data"]["configured"], json!(false));

    let (status, body) = post(
        &app,
        "/admin/auth/enroll",
        json!({ "setup_token": setup_token, "public_key": public, "device_name": "studio" }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let device_id = body["data"]["device_id"].as_str().unwrap().to_owned();

    // The token is spent: a second enrollment fails.
    let (status, _) = post(
        &app,
        "/admin/auth/enroll",
        json!({ "setup_token": setup_token, "public_key": public, "device_name": "again" }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Nonce, sign, exchange for a session token.
    let (_, body) = post(&app, "/admin/auth/nonce", json!({ "device_id": device_id }), None).await;
    let nonce = body["data"]["nonce"].as_str().unwrap().to_owned();
    let at = now_secs();
    let signature = hex::encode(
        key.sign(lazypock_api::auth::signed_message(&nonce, url, at).as_bytes())
            .to_bytes(),
    );
    let (status, body) = post(
        &app,
        "/admin/auth/token",
        json!({ "device_id": device_id, "nonce": nonce, "url": url, "timestamp": at, "signature": signature }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let session = body["data"]["token"].as_str().unwrap().to_owned();

    // A private route needs the token; with it, another device can be invited.
    let (status, _) = post(&app, "/admin/devices/invite", json!({ "device_name": "laptop" }), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = post(
        &app,
        "/admin/devices/invite",
        json!({ "device_name": "laptop" }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["setup_token"].as_str().unwrap().len(), 64);

    // The nonce was single use.
    let (status, _) = post(
        &app,
        "/admin/auth/token",
        json!({ "device_id": device_id, "nonce": nonce, "url": url, "timestamp": at, "signature": signature }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let _ = std::fs::remove_file(state_file);
}

/// The Studio's collection editor, end to end against a real database: create a
/// collection (table + RLS policies), add a field, set rules, then drop it.
/// Skipped when the test database is not up (see `LAZYPOCK_TEST_DATABASE_URL`).
#[tokio::test]
async fn the_admin_api_manages_collections_against_postgres() {
    let url = std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| TEST_URL.into());
    let db = Db::connect(&url, &DbOptions::default()).await.unwrap();
    let Ok(conn) = db.conn().await else {
        eprintln!("skipping: {url} is not reachable");
        return;
    };
    conn.batch_execute("drop schema public cascade; create schema public;")
        .await
        .unwrap();
    drop(conn);
    migrate::run(&db, migrate::SYSTEM).await.unwrap();

    let (app, setup_token, state_file) = app_and_token(db.clone());
    let session = enrol_and_sign_in(&app, &setup_token).await;

    // Without a superuser token nothing is reachable.
    let (status, _) = send(
        &app,
        "POST",
        "/api/collections",
        json!({ "name": "notes", "type": "base" }),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Create: the response is the Studio view, system fields included.
    let (status, body) = send(
        &app,
        "POST",
        "/api/collections",
        json!({
            "name": "notes",
            "type": "base",
            "fields": [{ "name": "title", "type": "text", "required": true }]
        }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], json!("notes"));
    let fields = body["fields"].as_array().unwrap();
    assert!(
        fields.iter().any(|f| f["name"] == json!("id") && f["system"] == json!(true)),
        "{body}"
    );
    assert!(fields.iter().any(|f| f["name"] == json!("title")));

    // The table exists and has row level security on.
    let on: bool = db
        .conn()
        .await
        .unwrap()
        .query_one(
            "select relrowsecurity from pg_class where relname = 'notes'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(on, "row level security must be enabled on a new collection");

    let (status, body) = send(&app, "GET", "/api/collections", Value::Null, Some(&session)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["totalItems"], json!(1));
    assert_eq!(body["items"][0]["name"], json!("notes"));

    // A field is added to the live table.
    let (status, body) = send(
        &app,
        "POST",
        "/api/collections/notes/fields",
        json!({ "name": "author", "type": "text" }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], json!("author"));
    assert_eq!(body["system"], json!(false));

    // Rules are stored, and a broken rule is refused before it reaches Postgres.
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/collections/notes",
        json!({ "rules": { "listRule": "author = 'me'", "createRule": "" } }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rules"]["listRule"], json!("author = 'me'"));

    let (status, body) = send(
        &app,
        "PATCH",
        "/api/collections/notes",
        json!({ "rules": { "listRule": "author = " } }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Unsupported field types are refused too.
    let (status, body) = send(
        &app,
        "POST",
        "/api/collections",
        json!({
            "name": "files",
            "type": "base",
            "fields": [{ "name": "attachment", "type": "file" }]
        }),
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Delete drops the table.
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/collections/notes",
        Value::Null,
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "GET",
        "/api/collections/notes",
        Value::Null,
        Some(&session),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let rows: i64 = db
        .conn()
        .await
        .unwrap()
        .query_one(
            "select count(*) from information_schema.tables \
             where table_schema = 'public' and table_name = 'notes'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(rows, 0, "the table must be gone after deleting the collection");

    let _ = std::fs::remove_file(state_file);
}
