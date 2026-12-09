//! Live test for `/api/files`: a library upload, the list page, and serving the
//! bytes back by the name the list hands out.
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test files
//! ```
//!
//! Without a reachable database the test reports and passes, as the records one does.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use lazypock_api::device::Auth;
use lazypock_api::{AppState, router};
use lazypock_core::Config;
use lazypock_core::log::{LogFormat, LogLevel};
use lazypock_db::migrate;
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::settings;
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, Ident, RequestContext, Rules, SchemaStore,
    records,
};
use serde_json::{Value, json};
use tower::ServiceExt;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

/// A 1x1 PNG: enough for `probe` to find a size, small enough to inline.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

fn rules(text: Value) -> Rules {
    serde_json::from_value(text).unwrap()
}

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

#[tokio::test]
async fn a_library_upload_lists_and_serves_by_name() {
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

    // A collection with one file field, open to everyone: the studio's path.
    let schemas = SchemaStore::new(db.clone());
    let mut photos = Collection::new("photos", CollectionType::Base).unwrap();
    photos.fields = vec![Field::new("photo", FieldType::File).unwrap()];
    let photos = schemas.create(&photos).await.unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-files-{}", std::process::id()));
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
    let app = router(&state.config).with_state(state.clone());

    // Nobody but the studio, until a rule says otherwise: the default of both rules.
    let (status, body) = upload(&app, "photo.png", "image/png").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _) = read(&app, "/api/files").await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Open to everyone, as a server without accounts has to be.
    settings::set_file_rules(
        &db,
        &settings::FileRules {
            read: Some(String::new()),
            write: Some(String::new()),
        },
    )
    .await
    .unwrap();

    // No collection/record/field parts: a library upload.
    let (status, body) = upload(&app, "photo.png", "image/png").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let name = body["data"]["name"].as_str().unwrap().to_string();
    assert!(name.ends_with(".png"), "{name}");
    assert_eq!(body["data"]["mime"], "image/png");
    let served_url = body["data"]["url"].as_str().unwrap().to_string();
    assert_eq!(served_url, format!("/api/files/{name}"));

    // The list hands out the same name and URL, newest first.
    let (status, list) = read(&app, "/api/files").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"]["totalItems"], 1);
    let item = &list["data"]["items"][0];
    assert_eq!(item["name"], name);
    assert_eq!(item["url"], served_url);
    assert_eq!(item["width"], 1);
    assert_eq!(item["height"], 1);

    // And the bytes come back by name, cacheable forever.
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&served_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(bytes.as_ref(), PNG);

    // A name nobody uploaded is a 404, and so is a variant asked to be absurd.
    let (status, _) = read(&app, "/api/files/nope.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = read(&app, &format!("{served_url}/9000x400")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A rule that wants a signed-in user hides the file from this anonymous request,
    // and the answer does not say whether the file exists.
    settings::set_file_rules(
        &db,
        &settings::FileRules {
            read: Some("@request.auth.id != ''".into()),
            write: Some(String::new()),
        },
    )
    .await
    .unwrap();
    let (status, _) = read(&app, &served_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    settings::set_file_rules(
        &db,
        &settings::FileRules {
            read: Some(String::new()),
            write: Some(String::new()),
        },
    )
    .await
    .unwrap();
    let (status, _) = read(&app, &served_url).await;
    assert_eq!(status, StatusCode::OK);

    // A record field holds the name, so the library file attaches as it is. The
    // studio writes with the owner context; `_files` has no policies, so a record
    // write under a caller's own role would not see the row.
    let row = records::create_as(
        &db,
        &photos,
        &RequestContext::owner(),
        &serde_json::json!({ "photo": name }),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(row["photo"], name);

    // The library keeps what no record owns, so the file is off that list now.
    let (status, list) = read(&app, "/api/files").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"]["totalItems"], 0);

    // The file is as public as the record naming it. `photos` starts closed to
    // everyone, so the attached file is not served either.
    let id = row["id"].as_str().unwrap().to_owned();
    let attached = format!("/api/files/photos/{id}/photo/{name}");
    let (status, _) = read(&app, &attached).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    schemas
        .set_rules(
            &Ident::new("photos").unwrap(),
            &rules(json!({ "viewRule": "" })),
        )
        .await
        .unwrap();
    let (status, _) = read(&app, &attached).await;
    assert_eq!(status, StatusCode::OK);

    // A name nobody uploaded is refused.
    let refused = records::create_as(
        &db,
        &photos,
        &RequestContext::owner(),
        &serde_json::json!({ "photo": "ghost.png" }),
        &[],
    )
    .await
    .unwrap_err();
    assert!(refused.to_string().contains("ghost.png"), "{refused}");

    // A file a record names cannot be deleted: the record would point at nothing.
    let (status, refused) = destroy(&app, &served_url).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("photos.photo"),
        "{refused}"
    );

    // Dropping the record takes its file with it, and the bytes follow the row.
    assert!(
        records::delete_as(&db, &photos, &RequestContext::owner(), &id)
            .await
            .unwrap()
    );
    let (status, _) = read(&app, &served_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    lazypock_api::files::reap(&state).await.unwrap();
    let leftovers: Vec<_> = std::fs::read_dir(dir.join("files").join("_library"))
        .map(|d| d.filter_map(|e| e.ok()).collect())
        .unwrap_or_default();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    // Nothing left to delete.
    let (status, _) = destroy(&app, &served_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    std::fs::remove_dir_all(&dir).ok();
}

async fn upload(app: &Router, filename: &str, mime: &str) -> (StatusCode, Value) {
    let boundary = "lazypock-boundary";
    let mut body = Vec::new();
    for line in [
        format!("--{boundary}"),
        format!("content-disposition: form-data; name=\"file\"; filename=\"{filename}\""),
        format!("content-type: {mime}"),
        String::new(),
    ] {
        body.extend_from_slice(line.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(PNG);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let request = Request::builder()
        .method("POST")
        .uri("/api/files")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    send(app, request).await
}

async fn destroy(app: &Router, path: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("DELETE")
        .uri(path)
        .body(Body::empty())
        .unwrap();
    send(app, request).await
}

async fn read(app: &Router, path: &str) -> (StatusCode, Value) {
    let request = Request::builder().uri(path).body(Body::empty()).unwrap();
    send(app, request).await
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
