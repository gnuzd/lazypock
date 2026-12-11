//! Live test for `/api/collections/{collection}/records`: the routes take the
//! collection name from the path, and the collection rules — not the caller —
//! decide what a request sees and writes.
//!
//! Needs a Postgres to play with and empties `public`, so point it at a scratch
//! database:
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test records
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
use lazypock_db::records;
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, Ident, RequestContext, Rules, SchemaStore,
    migrate,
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
async fn records_are_served_by_name_and_governed_by_rules() {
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
    let mut notes = Collection::new("notes", CollectionType::Base).unwrap();
    notes.fields = vec![Field::new("title", FieldType::Text).unwrap()];
    schemas.create(&notes).await.unwrap();
    // "" is the rule that lets everyone through; the public surface can be opened.
    schemas
        .set_rules(
            &Ident::new("notes").unwrap(),
            &rules(json!({
                "listRule": "", "viewRule": "", "createRule": "", "updateRule": "", "deleteRule": "",
            })),
        )
        .await
        .unwrap();

    // A collection nobody may read anonymously, holding one row that proves the
    // rules filter instead of the route refusing outright.
    let mut locked = Collection::new("locked", CollectionType::Base).unwrap();
    locked.fields = vec![Field::new("title", FieldType::Text).unwrap()];
    let locked = schemas.create(&locked).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("locked").unwrap(),
            &rules(json!({ "listRule": "@request.auth.id != ''" })),
        )
        .await
        .unwrap();
    let locked_id = records::create_as(
        &db,
        &locked,
        &RequestContext::owner(),
        &json!({"title": "hidden"}),
        &[],
    )
    .await
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Relations to expand: `authors` is open, `locked` above is not.
    let mut authors = Collection::new("authors", CollectionType::Base).unwrap();
    authors.fields = vec![Field::new("title", FieldType::Text).unwrap()];
    schemas.create(&authors).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("authors").unwrap(),
            &rules(json!({ "viewRule": "" })),
        )
        .await
        .unwrap();
    let authors = schemas.cache().get("authors").unwrap();
    let author_id = records::create_as(
        &db,
        &authors,
        &RequestContext::owner(),
        &json!({"title": "Ann"}),
        &[],
    )
    .await
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    let mut author = Field::new("author", FieldType::Relation).unwrap();
    author.options = json!({"collectionName": "authors", "maxSelect": 1});
    schemas
        .add_field(&Ident::new("notes").unwrap(), &author)
        .await
        .unwrap();

    // A relation the caller may list, so a dotted filter can reach it.
    let mut tags = Collection::new("tags", CollectionType::Base).unwrap();
    tags.fields = vec![Field::new("title", FieldType::Text).unwrap()];
    schemas.create(&tags).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("tags").unwrap(),
            &rules(json!({ "listRule": "", "viewRule": "" })),
        )
        .await
        .unwrap();
    let tags = schemas.cache().get("tags").unwrap();
    let tag_id = records::create_as(
        &db,
        &tags,
        &RequestContext::owner(),
        &json!({"title": "news"}),
        &[],
    )
    .await
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut tag = Field::new("tag", FieldType::Relation).unwrap();
    tag.options = json!({"collectionName": "tags", "maxSelect": 1});
    schemas
        .add_field(&Ident::new("notes").unwrap(), &tag)
        .await
        .unwrap();

    // A collection holding a row that points at a record an anonymous caller may
    // not read: the id stays, the expansion is null.
    let mut links = Collection::new("links", CollectionType::Base).unwrap();
    let mut blocked = Field::new("blocked", FieldType::Relation).unwrap();
    blocked.options = json!({"collectionName": "locked", "maxSelect": 1});
    links.fields = vec![blocked];
    schemas.create(&links).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("links").unwrap(),
            &rules(json!({ "listRule": "", "viewRule": "" })),
        )
        .await
        .unwrap();
    let links = schemas.cache().get("links").unwrap();
    let linked_hidden = records::create_as(
        &db,
        &links,
        &RequestContext::owner(),
        &json!({"blocked": &locked_id}),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(linked_hidden["blocked"], json!(&locked_id));

    let dir = std::env::temp_dir().join(format!("lazypock-api-records-{}", std::process::id()));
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
        db,
        schemas,
    );
    let app = router(&state.cors).with_state(state);

    // The name is a path segment: an unknown one is a 404, not a new route.
    let missing = call(&app, "GET", "/api/collections/nope/records", None).await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
    assert!(missing.1["message"].as_str().unwrap().contains("nope"));

    // Open collection: an anonymous caller creates, lists, changes and deletes.
    let created = call(
        &app,
        "POST",
        "/api/collections/notes/records",
        Some(json!({"title": "one"})),
    )
    .await;
    assert_eq!(created.0, StatusCode::OK);
    let id = created.1["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(created.1["data"]["title"], json!("one"));

    let listed = call(&app, "GET", "/api/collections/notes/records", None).await;
    assert_eq!(listed.0, StatusCode::OK);
    assert_eq!(listed.1["data"]["totalItems"], json!(1));
    assert_eq!(listed.1["data"]["perPage"], json!(30));
    assert_eq!(listed.1["data"]["items"][0]["title"], json!("one"));

    // The studio's table filter sends `title ~ 'term'`; a bare word matches anywhere.
    let matched = call(
        &app,
        "GET",
        "/api/collections/notes/records?filter=title%20~%20'o'",
        None,
    )
    .await;
    assert_eq!(matched.0, StatusCode::OK);
    assert_eq!(matched.1["data"]["totalItems"], json!(1));

    // The expressions the studio passes through verbatim: double quotes and `&&`.
    let compound = call(
        &app,
        "GET",
        "/api/collections/notes/records?filter=title%20~%20%22o%22%20%26%26%20title%20!%3D%20'zzz'",
        None,
    )
    .await;
    assert_eq!(compound.0, StatusCode::OK);
    assert_eq!(compound.1["data"]["totalItems"], json!(1));

    let missed = call(
        &app,
        "GET",
        "/api/collections/notes/records?filter=title%20~%20'zzz'",
        None,
    )
    .await;
    assert_eq!(missed.0, StatusCode::OK);
    assert_eq!(missed.1["data"]["totalItems"], json!(0));

    // A typo in the box must come back as a 400, not a 500.
    let broken = call(
        &app,
        "GET",
        "/api/collections/notes/records?filter=title%20%3D%3D",
        None,
    )
    .await;
    assert_eq!(broken.0, StatusCode::BAD_REQUEST);

    // The relation picker searches a target by its id or its display column.
    let by_id = call(
        &app,
        "GET",
        &format!(
            "/api/collections/notes/records?filter=id%20~%20'{}'",
            &id[..6]
        ),
        None,
    )
    .await;
    assert_eq!(by_id.0, StatusCode::OK);
    assert_eq!(by_id.1["data"]["totalItems"], json!(1));

    let path = format!("/api/collections/notes/records/{id}");
    let found = call(&app, "GET", &path, None).await;
    assert_eq!(found.0, StatusCode::OK);
    assert_eq!(found.1["data"]["id"], json!(id));

    let updated = call(&app, "PATCH", &path, Some(json!({"title": "two"}))).await;
    assert_eq!(updated.0, StatusCode::OK);
    assert_eq!(updated.1["data"]["title"], json!("two"));

    let deleted = call(&app, "DELETE", &path, None).await;
    assert_eq!(deleted.0, StatusCode::OK);
    assert_eq!(deleted.1["data"]["deleted"], json!(true));
    let again = call(&app, "DELETE", &path, None).await;
    assert_eq!(again.0, StatusCode::NOT_FOUND);
    let gone = call(&app, "GET", &path, None).await;
    assert_eq!(gone.0, StatusCode::NOT_FOUND);

    // Locked collection: the rule hides the row and refuses the insert.
    let hidden = call(&app, "GET", "/api/collections/locked/records", None).await;
    assert_eq!(hidden.0, StatusCode::OK);
    assert_eq!(hidden.1["data"]["totalItems"], json!(0));
    // The row exists and its id is known, but a missing view rule hides it.
    let hidden_by_id = call(
        &app,
        "GET",
        &format!("/api/collections/locked/records/{locked_id}"),
        None,
    )
    .await;
    assert_eq!(hidden_by_id.0, StatusCode::NOT_FOUND);

    let refused = call(
        &app,
        "POST",
        "/api/collections/locked/records",
        Some(json!({"title": "mine"})),
    )
    .await;
    assert_eq!(refused.0, StatusCode::FORBIDDEN);

    // ---- expand: relation ids come back as records --------------------------
    let authored = call(
        &app,
        "POST",
        "/api/collections/notes/records",
        Some(json!({"title": "authored", "author": &author_id, "tag": &tag_id})),
    )
    .await;
    assert_eq!(authored.0, StatusCode::OK, "{}", authored.1);
    let id = authored.1["data"]["id"].as_str().unwrap().to_string();

    // The target has a `viewRule` and no `listRule`: listing it directly shows
    // nothing, yet the expansion still resolves — expansion is a read of the
    // related record, so that record's view rule is what counts.
    let authors_listed = call(&app, "GET", "/api/collections/authors/records", None).await;
    assert_eq!(authors_listed.1["data"]["totalItems"], json!(0));

    let expanded = call(
        &app,
        "GET",
        "/api/collections/notes/records?expand=author",
        None,
    )
    .await;
    assert_eq!(expanded.0, StatusCode::OK);
    let items = expanded.1["data"]["items"].as_array().unwrap().clone();
    let row = items.iter().find(|r| r["id"] == json!(&id)).unwrap();
    assert_eq!(row["author"], json!(&author_id), "the id is kept");
    assert_eq!(row["expand"]["author"]["title"], json!("Ann"));

    // `*` is every relation on the collection.
    let all = call(&app, "GET", "/api/collections/notes/records?expand=*", None).await;
    assert_eq!(all.0, StatusCode::OK);
    let all = all.1["data"]["items"].as_array().unwrap().clone();
    let row = all.iter().find(|r| r["id"] == json!(&id)).unwrap();
    assert_eq!(row["expand"]["author"]["title"], json!("Ann"));

    // A target the caller may not read expands to null; the row itself is served.
    let guarded = call(
        &app,
        "GET",
        "/api/collections/links/records?expand=blocked",
        None,
    )
    .await;
    assert_eq!(guarded.0, StatusCode::OK);
    let row = &guarded.1["data"]["items"][0];
    assert_eq!(row["blocked"], json!(&locked_id));
    assert_eq!(row["expand"]["blocked"], Value::Null);

    // One record expands the same way.
    let one = call(
        &app,
        "GET",
        &format!("/api/collections/notes/records/{id}?expand=author"),
        None,
    )
    .await;
    assert_eq!(one.0, StatusCode::OK);
    assert_eq!(one.1["data"]["expand"]["author"]["title"], json!("Ann"));

    // A dotted name expands the related record and keeps only those fields.
    let nested = call(
        &app,
        "GET",
        "/api/collections/notes/records?expand=author.title",
        None,
    )
    .await;
    assert_eq!(nested.0, StatusCode::OK, "{}", nested.1);
    let items = nested.1["data"]["items"].as_array().unwrap().clone();
    let row = items.iter().find(|r| r["id"] == json!(&id)).unwrap();
    assert_eq!(row["expand"]["author"]["title"], json!("Ann"));
    assert!(row["expand"]["author"].get("email").is_none(), "projected");

    // The same dotted path filters and sorts through the relation. The related
    // records are read under the list action, so `tags` (listable) is reachable
    // while `authors` (view-only) is not.
    let filtered = call(
        &app,
        "GET",
        "/api/collections/notes/records?filter=tag.title%20%3D%20%22news%22",
        None,
    )
    .await;
    assert_eq!(filtered.0, StatusCode::OK, "{}", filtered.1);
    assert_eq!(filtered.1["data"]["totalItems"], json!(1));
    let sorted = call(
        &app,
        "GET",
        "/api/collections/notes/records?sort=tag.title",
        None,
    )
    .await;
    assert_eq!(sorted.0, StatusCode::OK, "{}", sorted.1);

    // A name that is not a relation is a 400, not a silent no-op.
    let bad = call(
        &app,
        "GET",
        "/api/collections/notes/records?expand=title",
        None,
    )
    .await;
    assert_eq!(bad.0, StatusCode::BAD_REQUEST);
    for path in [
        "expand=author.nope",
        "expand=title.x",
        "filter=author.nope%20%3D%201",
        "sort=author.nope",
    ] {
        let bad = call(
            &app,
            "GET",
            &format!("/api/collections/notes/records?{path}"),
            None,
        )
        .await;
        assert_eq!(bad.0, StatusCode::BAD_REQUEST, "{path}");
    }

    std::fs::remove_dir_all(&dir).ok();
}

async fn call(app: &Router, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let request = match body {
        Some(body) => Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty()),
    }
    .unwrap();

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
