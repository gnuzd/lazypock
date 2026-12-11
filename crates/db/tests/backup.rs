//! A live round trip: export a database, wipe it, import the archive back.
//!
//! Needs the same scratch Postgres as `live.rs`; without one the test reports and
//! passes so `cargo test` works on a machine that has no database.
//!
//! ```sh
//! cargo test -p lazypock-db --test backup
//! ```

use std::io::Cursor;

use lazypock_db::backup::{self, ImportOptions};
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::records::{self, ListParams};
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, RequestContext, SchemaStore, migrate,
};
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
        .unwrap();
    migrate::run(&db, migrate::SYSTEM).await.unwrap();
    Some(db)
}

fn text(name: &str, required: bool) -> Field {
    let mut f = Field::new(name, FieldType::Text).unwrap();
    f.required = required;
    f
}

#[tokio::test]
async fn export_then_import_restores_collections_records_and_files() {
    let Some(db) = fresh().await else { return };
    let store = SchemaStore::new(db.clone());

    let mut posts = Collection::new("posts", CollectionType::Base).unwrap();
    posts.fields.push(text("title", true));
    let posts = store.create(&posts).await.unwrap();

    for title in ["one", "two"] {
        records::create_as(
            &db,
            &posts,
            &RequestContext::owner(),
            &json!({ "title": title }),
            &[],
        )
        .await
        .unwrap();
    }

    // A file row: the export carries the metadata, the bytes stay on the server.
    db.conn()
        .await
        .unwrap()
        .execute(
            "insert into _files (id, filename, size, storage_path) values ('f1', 'a.png', 12, 'a.png')",
            &[],
        )
        .await
        .unwrap();

    let mut zip = Vec::new();
    let summary = backup::export(&db, &mut zip).await.unwrap();
    assert_eq!(summary.collections, 1);
    assert_eq!(summary.records, 2);
    assert_eq!(summary.files, 1);
    assert!(zip.starts_with(b"PK"));

    // Everything the archive claims to hold, gone.
    db.conn()
        .await
        .unwrap()
        .batch_execute("drop schema public cascade; create schema public;")
        .await
        .unwrap();
    migrate::run(&db, migrate::SYSTEM).await.unwrap();
    let store = SchemaStore::new(db.clone());

    let report = backup::import(
        &db,
        &store,
        Cursor::new(zip.clone()),
        &ImportOptions {
            delete_missing: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(report.collections_created, 1);
    assert_eq!(report.records_created, 2);
    assert_eq!(report.files, 1);

    let schema = store.cache().snapshot();
    let posts = schema.get("posts").unwrap();
    let page = records::list_as(
        &db,
        posts,
        &RequestContext::owner(),
        &ListParams {
            page: 1,
            per_page: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(page.total_items, 2);

    // `delete_missing` is the only thing that drops a collection the archive omits.
    store
        .create(&Collection::new("extra", CollectionType::Base).unwrap())
        .await
        .unwrap();
    backup::import(
        &db,
        &store,
        Cursor::new(zip.clone()),
        &ImportOptions {
            delete_missing: false,
        },
    )
    .await
    .unwrap();
    assert!(store.cache().snapshot().get("extra").is_some());

    let report = backup::import(
        &db,
        &store,
        Cursor::new(zip),
        &ImportOptions {
            delete_missing: true,
        },
    )
    .await
    .unwrap();
    assert!(store.cache().snapshot().get("extra").is_none());
    assert!(report.notes.iter().any(|n| n.contains("extra")));
}
