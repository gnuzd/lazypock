//! Live test for manifest-declared plugin collections: creation, re-enable
//! adoption, conflict refusal, and purge on uninstall.
//!
//! Needs a Postgres to play with and empties `public`. Without a reachable
//! database the test reports and passes.

use lazypock_api::plugins::PluginManager;
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::{Collection, CollectionType, Field, FieldType, SchemaStore, migrate};
use lazypock_plugins::{DbPluginBackend, PluginHostBackend};
use serde_json::json;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

fn manifest(fields: &str) -> String {
    format!(
        "id = \"guest\"\nname = \"Guest\"\nversion = \"0.1.0\"\napi = 1\nentry = \"guest.wasm\"\n\
         [[collections]]\nname = \"tickets\"\n{fields}\n\
         [[collections]]\nname = \"comments\"\n\
         [[collections.fields]]\nname = \"ticket\"\ntype = \"relation\"\ncollection = \"tickets\"\n"
    )
}

#[tokio::test]
async fn plugin_collections_are_reconciled_and_purged() {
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

    // Missing from the test environment, so accept the unsigned fixture.
    unsafe {
        std::env::set_var("LAZYPOCK_ALLOW_UNSIGNED_PLUGINS", "1");
    }
    let schemas = SchemaStore::new(db.clone());
    schemas.reload().await.unwrap();
    let plugins = PluginManager::new(db.clone(), schemas.clone());
    let wasm = include_bytes!("../../plugins/tests/fixtures/guest.wasm").to_vec();

    plugins
        .install(manifest(""), wasm.clone(), None)
        .await
        .unwrap();
    plugins.set_enabled("guest", true).await.unwrap();

    let tickets = schemas.get("tickets").unwrap();
    assert_eq!(tickets.plugin_id.as_deref(), Some("guest"));
    assert!(tickets.fields.is_empty());
    let comments = schemas.get("comments").unwrap();
    assert_eq!(comments.plugin_id.as_deref(), Some("guest"));
    let relation = comments
        .fields
        .iter()
        .find(|f| f.name.as_str() == "ticket")
        .unwrap();
    assert_eq!(relation.ty, FieldType::Relation);
    assert_eq!(
        relation
            .options
            .get("collectionName")
            .and_then(|v| v.as_str()),
        Some("tickets")
    );
    let tickets_id = tickets.id.clone();

    // Reinstalling with a new field keeps the existing collection and adopts it.
    let with_field =
        manifest("[[collections.fields]]\nname = \"title\"\ntype = \"text\"\nrequired = true\n");
    plugins
        .install(with_field, wasm.clone(), None)
        .await
        .unwrap();
    plugins.set_enabled("guest", true).await.unwrap();
    let tickets = schemas.get("tickets").unwrap();
    assert_eq!(tickets.id, tickets_id);
    assert!(tickets.fields.iter().any(|f| f.name.as_str() == "title"));

    let backend = DbPluginBackend::new(
        db.clone(),
        tokio::runtime::Handle::current(),
        None,
        1024 * 1024,
        std::time::Duration::from_secs(5),
    );
    let record = tokio::task::spawn_blocking(move || {
        backend.record_create("guest", "tickets", br#"{"title":"hello"}"#.to_vec())
    })
    .await
    .unwrap()
    .unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    assert_eq!(record.get("title").and_then(|v| v.as_str()), Some("hello"));
    let id = record
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap()
        .to_string();

    let backend = DbPluginBackend::new(
        db.clone(),
        tokio::runtime::Handle::current(),
        None,
        1024 * 1024,
        std::time::Duration::from_secs(5),
    );
    let (got, listed, updated, deleted, after, gone) = tokio::task::spawn_blocking(move || {
        let got = backend.record_get("guest", "tickets", &id)?.unwrap();
        let listed = backend.record_list("guest", "tickets", "", 1, 10)?;
        let updated = backend
            .record_update("guest", "tickets", &id, br#"{"title":"updated"}"#.to_vec())?
            .unwrap();
        let after = backend.record_get("guest", "tickets", &id)?;
        let deleted = backend.record_delete("guest", "tickets", &id)?;
        let gone = backend.record_get("guest", "tickets", &id)?;
        Ok::<_, lazypock_core::Error>((got, listed, updated, deleted, after, gone))
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&got)
            .unwrap()
            .get("title")
            .and_then(|v| v.as_str()),
        Some("hello")
    );
    let listed: serde_json::Value = serde_json::from_slice(&listed).unwrap();
    assert_eq!(listed.get("totalItems").and_then(|v| v.as_u64()), Some(1));
    assert_eq!(listed["items"][0]["title"].as_str(), Some("hello"));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&updated)
            .unwrap()
            .get("title")
            .and_then(|v| v.as_str()),
        Some("updated")
    );
    let after = after.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&after)
            .unwrap()
            .get("title")
            .and_then(|v| v.as_str()),
        Some("updated")
    );
    assert!(deleted);
    assert!(gone.is_none());

    // A user collection pointing at a plugin collection blocks purging.
    let mut refs = Collection::new("refs", CollectionType::Base).unwrap();
    let mut ticket = Field::new("ticket", FieldType::Relation).unwrap();
    ticket.options = json!({"collectionName": "tickets"});
    refs.fields = vec![ticket];
    schemas.create(&refs).await.unwrap();
    let backend = DbPluginBackend::new(
        db.clone(),
        tokio::runtime::Handle::current(),
        None,
        1024 * 1024,
        std::time::Duration::from_secs(5),
    );
    let denied = tokio::task::spawn_blocking(move || {
        let create = backend
            .record_create("guest", "refs", b"{}".to_vec())
            .unwrap_err();
        let get = backend.record_get("guest", "refs", "x").unwrap_err();
        let list = backend.record_list("guest", "refs", "", 1, 10).unwrap_err();
        let update = backend
            .record_update("guest", "refs", "x", b"{}".to_vec())
            .unwrap_err();
        let delete = backend.record_delete("guest", "refs", "x").unwrap_err();
        [create, get, list, update, delete].map(|e| e.to_string())
    })
    .await
    .unwrap();
    for message in denied {
        assert!(message.contains("does not own"), "{message}");
    }
    assert!(plugins.delete("guest", true).await.is_err());
    schemas
        .delete(&lazypock_db::Ident::new("refs").unwrap())
        .await
        .unwrap();

    // Deleting without purge keeps collections and data for a later reinstall.
    plugins.delete("guest", false).await.unwrap();
    assert!(schemas.get("tickets").is_some());

    // A user-owned collection with a declared name is a conflict.
    let mut taken = Collection::new("tickets", CollectionType::Base).unwrap();
    taken.plugin_id = Some("other".into());
    schemas
        .delete(&lazypock_db::Ident::new("tickets").unwrap())
        .await
        .unwrap();
    schemas
        .delete(&lazypock_db::Ident::new("comments").unwrap())
        .await
        .unwrap();
    schemas.create(&taken).await.unwrap();
    plugins
        .install(manifest(""), wasm.clone(), None)
        .await
        .unwrap();
    assert!(plugins.set_enabled("guest", true).await.is_err());
    assert!(
        schemas.get("comments").is_none(),
        "failed enable must not create collections"
    );

    // Purging removes every collection the plugin owns.
    schemas
        .delete(&lazypock_db::Ident::new("tickets").unwrap())
        .await
        .unwrap();
    plugins.install(manifest(""), wasm, None).await.unwrap();
    plugins.set_enabled("guest", true).await.unwrap();
    assert!(schemas.get("tickets").is_some());
    plugins.delete("guest", true).await.unwrap();
    assert!(schemas.get("tickets").is_none());
    assert!(schemas.get("comments").is_none());
}
