//! One live test for the parts unit tests cannot reach: migrations, the DDL a
//! collection change runs, and row-level security actually filtering rows.
//!
//! Needs a Postgres to play with. It empties `public` in the database it is
//! pointed at, so point it at a scratch database:
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-db --test live
//! ```
//!
//! Without a reachable database the test reports and passes, so `cargo test`
//! still works on a machine that has no Postgres.

use lazypock_db::migrate;
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::records::{self, ListParams};
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, Ident, RequestContext, Rules, SchemaStore, logs,
};
use serde_json::json;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

fn field(name: &str, ty: FieldType, required: bool) -> Field {
    let mut f = Field::new(name, ty).unwrap();
    f.required = required;
    f
}

#[tokio::test]
async fn migrations_ddl_rules_and_records_work_against_postgres() {
    let db = match Db::connect(&url(), &DbOptions::default()).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };

    // Building the pool does not touch the network, so the first checkout is what
    // proves a database is there.
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };

    // Start from an empty database: the ledger lives in `_migrations`, so a stale
    // one would skip migrations and leave the tables missing.
    conn.batch_execute("drop schema public cascade; create schema public;")
        .await
        .unwrap();
    drop(conn);

    let first = migrate::run(&db, migrate::SYSTEM).await.unwrap();
    assert_eq!(first.applied, (1..=28).collect::<Vec<i64>>());
    assert_eq!(first.current, Some(28));

    // Re-running is a no-op: the ledger is checksum-verified, not reapplied.
    let again = migrate::run(&db, migrate::SYSTEM).await.unwrap();
    assert!(again.applied.is_empty());

    // ---- collections: create, change a field, then load the cache -------------
    let store = SchemaStore::new(db.clone());

    // A multi select is an array column; single select stays text.
    let mut tags = field("tags", FieldType::Select, false);
    tags.options = json!({"values": ["a", "b"], "maxSelect": 3});

    let mut notes = Collection::new("notes", CollectionType::Base).unwrap();
    notes.plugin_id = Some("plugin-test".into());
    notes.fields = vec![
        field("title", FieldType::Text, true),
        field("author", FieldType::Text, false),
        field("meta", FieldType::Json, false),
        tags,
    ];
    let created = store.create(&notes).await.unwrap();
    assert_eq!(created.name, Ident::new("notes").unwrap());
    assert_eq!(created.fields.len(), 4);
    assert_eq!(created.plugin_id.as_deref(), Some("plugin-test"));

    store
        .add_field(
            &Ident::new("notes").unwrap(),
            &field("score", FieldType::Number, false),
        )
        .await
        .unwrap();

    let rules: Rules = serde_json::from_value(json!({
        "listRule": "@request.auth.id != '' || author = 'me'",
        "createRule": "author = 'me'",
    }))
    .unwrap();
    store
        .set_rules(&Ident::new("notes").unwrap(), &rules)
        .await
        .unwrap();

    // A rule that does not parse is refused while the collection still works.
    let bad: Rules = serde_json::from_value(json!({"listRule": "author = "})).unwrap();
    assert!(
        store
            .set_rules(&Ident::new("notes").unwrap(), &bad)
            .await
            .is_err(),
        "a filter that does not parse must not reach a policy"
    );

    // The schema cache is reloaded by every change above.
    let schema = store.cache().snapshot();
    let notes = schema.get("notes").unwrap();
    assert_eq!(notes.fields.len(), 5, "the added field is in the cache");
    assert_eq!(notes.plugin_id.as_deref(), Some("plugin-test"));
    assert!(notes.column_kind("score").is_some());
    // The studio sends the whole list; its order is the display order.
    let ids = |names: &[&str]| -> Vec<String> {
        names
            .iter()
            .map(|n| {
                notes
                    .fields
                    .iter()
                    .find(|f| f.name.as_str() == *n)
                    .unwrap()
                    .id
                    .clone()
            })
            .collect()
    };
    store
        .set_field_positions(
            &Ident::new("notes").unwrap(),
            &ids(&["score", "tags", "meta", "author", "title"]),
        )
        .await
        .unwrap();
    let reordered = store.cache().get("notes").unwrap();
    let seen: Vec<&str> = reordered
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .filter(|n| ["score", "tags", "meta", "author", "title"].contains(n))
        .collect();
    assert_eq!(seen, ["score", "tags", "meta", "author", "title"]);

    // ---- a field that exists: flags and options are settings, the type is not --
    let notes_ident = Ident::new("notes").unwrap();
    let stored = |name: &str| -> Field {
        store
            .cache()
            .get("notes")
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name.as_str() == name)
            .unwrap()
            .clone()
    };

    let mut author = stored("author");
    author.required = true;
    author.is_unique = true;
    author.options = json!({"help": "who wrote it", "indexed": true});
    let changed = store.update_field(&notes_ident, &author).await.unwrap();
    assert!(changed.required);
    assert!(changed.is_unique);

    let conn = db.conn().await.unwrap();
    let nullable: String = conn
        .query_one(
            "select is_nullable from information_schema.columns \
             where table_name = 'notes' and column_name = 'author'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(nullable, "NO", "required became a not-null constraint");
    let indexes: i64 = conn
        .query_one(
            "select count(*) from pg_indexes where tablename = 'notes' \
             and indexname in ('idx_notes_author', 'idx_notes_author_idx')",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(indexes, 2, "unique and indexed both became real indexes");
    drop(conn);

    // The column type is a migration, not a setting: both are refused.
    let mut wrong_type = stored("author");
    wrong_type.ty = FieldType::Number;
    assert!(
        store.update_field(&notes_ident, &wrong_type).await.is_err(),
        "a text column cannot become a number column"
    );
    let mut wrong_shape = stored("tags");
    wrong_shape.options = json!({"values": ["a", "b"], "maxSelect": 1});
    assert!(
        store
            .update_field(&notes_ident, &wrong_shape)
            .await
            .is_err(),
        "a multi select column cannot become single"
    );

    // Back to optional, so the records created below can leave it empty.
    let mut relaxed = stored("author");
    relaxed.required = false;
    relaxed.is_unique = false;
    relaxed.options = json!({});
    store.update_field(&notes_ident, &relaxed).await.unwrap();
    let back: String = db
        .conn()
        .await
        .unwrap()
        .query_one(
            "select is_nullable from information_schema.columns \
             where table_name = 'notes' and column_name = 'author'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        back, "YES",
        "dropping required drops the not-null constraint"
    );

    let admin = notes.to_admin_json();
    assert_eq!(admin["fields"][0]["name"], json!("id"));
    assert_eq!(
        admin["rules"]["listRule"],
        json!("@request.auth.id != '' || author = 'me'")
    );

    // ---- records, as the owner: rules do not apply ---------------------------
    let owner = RequestContext::owner();
    let mine = records::create_as(
        &db,
        notes,
        &owner,
        &json!({"title": "mine", "author": "me", "meta": {"a": [1, 2]}, "tags": ["a", "b"]}),
        &[],
    )
    .await
    .unwrap();
    records::create_as(
        &db,
        notes,
        &owner,
        &json!({"title": "theirs", "author": "you"}),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(mine["title"], json!("mine"));
    assert_eq!(mine["meta"], json!({"a": [1, 2]}), "jsonb round trip");
    assert_eq!(mine["tags"], json!(["a", "b"]), "text[] round trip");
    assert!(
        records::create_as(
            &db,
            notes,
            &owner,
            &json!({"title": "x", "tags": ["nope"]}),
            &[]
        )
        .await
        .is_err(),
        "a value outside values is refused"
    );
    let all = records::list_as(&db, notes, &owner, &ListParams::default())
        .await
        .unwrap();
    assert_eq!(all.total_items, 2);

    // ---- realtime: the trigger records the writing connection -----------------
    let conn = db.conn().await.unwrap();
    let logged: Option<String> = conn
        .query_one(
            "select origin from _rt_log where record_id = $1 and op = 'create'",
            &[&mine["id"].as_str().unwrap()],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(logged, None, "a write without a device id has no origin");

    let device = RequestContext::owner().with_connection_id("device-a");
    let extra = records::create_as(
        &db,
        notes,
        &device,
        &json!({"title": "realtime scratch"}),
        &[],
    )
    .await
    .unwrap();
    let id = extra["id"].as_str().unwrap();
    records::update_as(
        &db,
        notes,
        &device,
        id,
        &json!({"title": "realtime scratch 2"}),
        &[],
    )
    .await
    .unwrap();
    records::delete_as(&db, notes, &device, id).await.unwrap();

    let origins: Vec<Option<String>> = conn
        .query(
            "select origin from _rt_log where record_id = $1 order by id",
            &[&id],
        )
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    assert_eq!(
        origins,
        vec![
            Some("device-a".to_string()),
            Some("device-a".to_string()),
            Some("device-a".to_string())
        ]
    );

    // The studio's records table pages through these: 1-based page, total count.
    let first = records::list_as(
        &db,
        notes,
        &owner,
        &ListParams {
            per_page: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let second = records::list_as(
        &db,
        notes,
        &owner,
        &ListParams {
            page: 2,
            per_page: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!((first.items.len(), second.items.len()), (1, 1));
    assert_eq!((first.page, first.total_items), (1, 2));
    assert_ne!(first.items[0], second.items[0], "page 2 is a different row");

    // The studio's drawer: create, update, delete, each as the owner.
    let scratch = records::create_as(&db, notes, &owner, &json!({"title": "scratch"}), &[])
        .await
        .unwrap();
    let id = scratch["id"].as_str().unwrap().to_string();
    let changed = records::update_as(&db, notes, &owner, &id, &json!({"title": "renamed"}), &[])
        .await
        .unwrap()
        .expect("the record exists");
    assert_eq!(changed["title"], json!("renamed"));
    assert!(records::delete_as(&db, notes, &owner, &id).await.unwrap());
    assert!(
        !records::delete_as(&db, notes, &owner, &id).await.unwrap(),
        "a second delete finds nothing"
    );

    // Required fields and unknown keys are still refused.
    assert!(
        records::create_as(&db, notes, &owner, &json!({"author": "me"}), &[])
            .await
            .is_err()
    );
    assert!(
        records::create_as(&db, notes, &owner, &json!({"title": "x", "nope": 1}), &[])
            .await
            .is_err()
    );

    // ---- records, anonymous: Postgres applies the rules ----------------------
    let anon = RequestContext::anonymous();
    let visible = records::list_as(
        &db,
        notes,
        &anon,
        &ListParams {
            filter: Some("title ~ 'i'"),
            sort: Some("-created"),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(visible.total_items, 1, "the list rule hides the other row");
    assert_eq!(visible.items[0]["author"], json!("me"));

    let forbidden = records::create_as(
        &db,
        notes,
        &anon,
        &json!({"title": "sneaky", "author": "you"}),
        &[],
    )
    .await;
    assert_eq!(
        forbidden.unwrap_err().status_code(),
        403,
        "the insert policy refused the row"
    );

    // A password credential never comes back, whatever the row holds.
    let mut users = Collection::new("users", CollectionType::Auth).unwrap();
    users.fields = vec![field("name", FieldType::Text, false)];
    let users = store.create(&users).await.unwrap();
    let ctx = RequestContext::owner();
    let user = records::create_as(
        &db,
        &users,
        &ctx,
        &json!({"email": "a@b.co", "name": "A"}),
        &[("password_hash", "hash")],
    )
    .await
    .unwrap();
    assert!(user.get("password_hash").is_none(), "{user}");
    store.delete(&Ident::new("users").unwrap()).await.unwrap();

    // ---- relation, geoPoint and file fields ---------------------------------
    let mut location = field("location", FieldType::GeoPoint, false);
    location.options = json!({});
    let mut rel = field("rel", FieldType::Relation, false);
    rel.options = json!({"collectionName": "notes"});
    let mut photo = field("photo", FieldType::File, false);
    photo.options = json!({"maxSize": 1024, "mimeTypes": ["image/*"]});
    let notes = Ident::new("notes").unwrap();
    store.add_field(&notes, &location).await.unwrap();
    store.add_field(&notes, &rel).await.unwrap();
    store.add_field(&notes, &photo).await.unwrap();
    let linked = store.cache().get("notes").unwrap();

    let point = json!({"type": "Point", "coordinates": [10.5, -20]});
    let with_rel = records::create_as(
        &db,
        &linked,
        &owner,
        &json!({"title": "linked", "location": point, "rel": mine["id"]}),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(with_rel["location"], point, "GeoJSON round trip");

    // A relation must name a live record in the target collection.
    assert!(
        records::create_as(
            &db,
            &linked,
            &owner,
            &json!({"title": "dangling", "rel": "aaaaaaaaaaaaaaa"}),
            &[],
        )
        .await
        .is_err(),
        "a relation to a missing record is refused"
    );

    // A file field holds the name of a `_files` row, within its size and types. A
    // library row is adopted by the first record that names it.
    let stored = "ab12cd34ef56ghi.webp";
    lazypock_db::files::insert(
        &db,
        &lazypock_db::files::NewFile {
            filename: stored,
            extension: "webp",
            mime_type: "image/webp",
            size: 10,
            storage_path: "_library/ab12cd34ef56ghi.webp",
            collection_name: "",
            record_id: "",
            field_name: "",
            origin: "field",
            width: Some(4),
            height: Some(4),
            uploaded_by: "",
        },
        &lazypock_db::files::next_id(),
    )
    .await
    .unwrap();
    let with_photo = records::create_as(
        &db,
        &linked,
        &owner,
        &json!({"title": "pictured", "photo": stored}),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(with_photo["photo"], json!(stored));
    assert!(
        records::create_as(
            &db,
            &linked,
            &owner,
            &json!({"title": "nameless", "photo": "nope.webp"}),
            &[],
        )
        .await
        .is_err(),
        "a file that does not exist is refused"
    );

    // It now belongs to that record; a second record cannot name it as well.
    let taken = records::create_as(
        &db,
        &linked,
        &owner,
        &json!({"title": "copycat", "photo": stored}),
        &[],
    )
    .await
    .unwrap_err();
    assert!(
        taken.to_string().contains("belongs to another record"),
        "{taken}"
    );
    assert!(
        lazypock_db::files::by_name(&db, stored)
            .await
            .unwrap()
            .is_some_and(|row| row.record == with_photo["id"].as_str().unwrap()),
        "the row names the record that took it"
    );

    // ---- delete a collection: the table goes with it -------------------------
    store.delete(&Ident::new("notes").unwrap()).await.unwrap();
    assert!(store.cache().snapshot().get("notes").is_none());
    let gone = records::list_as(&db, &linked, &owner, &ListParams::default()).await;
    assert!(gone.is_err(), "the dropped table is gone for good");

    // The cache knows no collection is left.
    assert_eq!(store.cache().snapshot().len(), 0);

    // ---- request logs: insert, page, retain, clear ---------------------------
    logs::insert(
        &db,
        &logs::NewLog {
            method: "GET".into(),
            path: "/api/collections/notes/records".into(),
            status: 200,
            duration_ms: 1.5,
            ip: Some("10.0.0.1".into()),
            user_agent: Some("live-test".into()),
            referer: None,
            collection: Some("notes".into()),
        },
    )
    .await
    .unwrap();
    let page = logs::list(&db, 1, 10, &logs::LogFilter::default())
        .await
        .unwrap();
    assert_eq!(page.total_items, 1);
    assert_eq!(page.items[0].ip.as_deref(), Some("10.0.0.1"));
    assert!(
        page.items[0].created.ends_with('Z'),
        "{}",
        page.items[0].created
    );
    assert_eq!(page.items[0].updated, page.items[0].created);
    // Filters narrow the same query the page uses.
    assert_eq!(
        logs::list(
            &db,
            1,
            10,
            &logs::LogFilter {
                method: Some("POST".into()),
                ..Default::default()
            }
        )
        .await
        .unwrap()
        .total_items,
        0,
        "a method that never ran finds nothing"
    );
    assert_eq!(
        logs::list(
            &db,
            1,
            10,
            &logs::LogFilter {
                method: Some("GET".into()),
                status_class: Some(2),
                collection: Some("notes".into()),
            }
        )
        .await
        .unwrap()
        .total_items,
        1
    );

    logs::set_retention(&db, Some(30)).await.unwrap();
    assert_eq!(logs::retention(&db).await.unwrap(), Some(30));
    logs::set_retention(&db, Some(0)).await.unwrap();
    assert_eq!(logs::retention(&db).await.unwrap(), None);
    assert_eq!(logs::purge(&db, Some(7)).await.unwrap(), 0);

    assert_eq!(logs::clear(&db).await.unwrap(), 1);
    assert_eq!(
        logs::list(&db, 1, 10, &logs::LogFilter::default())
            .await
            .unwrap()
            .total_items,
        0
    );

    // Every system table ends in the same pair; `_migrations` is bookkeeping.
    let bare: i64 = db
        .conn()
        .await
        .unwrap()
        .query_typed(
            "select count(*) from information_schema.tables t \
             where t.table_schema = 'public' and t.table_type = 'BASE TABLE' \
               and t.table_name <> '_migrations' \
               and (not exists (select 1 from information_schema.columns c \
                                where c.table_schema = t.table_schema and c.table_name = t.table_name \
                                  and c.column_name = 'created') \
                 or not exists (select 1 from information_schema.columns c \
                                where c.table_schema = t.table_schema and c.table_name = t.table_name \
                                  and c.column_name = 'updated'))",
            &[],
        )
        .await
        .unwrap()
        .first()
        .unwrap()
        .get(0);
    assert_eq!(bare, 0, "a system table is missing created or updated");

    oauth_round_trip(&db).await;
}

#[tokio::test]
async fn listen_receives_notifications() {
    use std::time::Duration;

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

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let listening = db.clone();
    let task = tokio::spawn(async move {
        let _ = listening
            .listen(move |payload| {
                let _ = tx.send(payload.to_string());
            })
            .await;
    });

    for _ in 0..20 {
        conn.simple_query("select pg_notify('lazypock_rt', 'probe')")
            .await
            .unwrap();
        if let Ok(Some(payload)) = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await
        {
            assert_eq!(payload, "probe");
            task.abort();
            return;
        }
    }
    task.abort();
    panic!("listener did not receive a notification");
}

/// `_auth_origins` and `_external_auths` as the API uses them: a flow is found by
/// its state hash alone and only once, and a link is replaceable. Runs inside the
/// one test because both would otherwise drop the same schema at the same time.
async fn oauth_round_trip(db: &Db) {
    use lazypock_db::oauth;

    let state = "hash-of-a-state";
    oauth::start_flow(
        db,
        "users_id",
        state,
        &json!({ "provider": "google", "verifier": "v", "origin": "https://app.test" }),
    )
    .await
    .unwrap();

    let (collection, flow) = oauth::take_flow(db, state).await.unwrap().unwrap();
    assert_eq!(collection, "users_id");
    assert_eq!(flow["provider"], json!("google"));
    // A state works once, whatever happens next.
    assert!(oauth::take_flow(db, state).await.unwrap().is_none());
    assert!(
        oauth::take_flow(db, "some-other-state")
            .await
            .unwrap()
            .is_none()
    );

    // An abandoned flow ages out.
    oauth::start_flow(db, "users_id", "old", &json!({}))
        .await
        .unwrap();
    let conn = db.conn().await.unwrap();
    conn.batch_execute("update _auth_origins set created = now() - interval '1 hour'")
        .await
        .unwrap();
    assert!(oauth::take_flow(db, "old").await.unwrap().is_none());

    // One identity, one link — re-linking the same provider id replaces the pair
    // instead of failing on the unique index.
    assert!(
        oauth::linked(db, "users_id", "google", "sub-1")
            .await
            .unwrap()
            .is_none()
    );
    oauth::link(db, "users_id", "google", "sub-1", "user_a")
        .await
        .unwrap();
    assert_eq!(
        oauth::linked(db, "users_id", "google", "sub-1")
            .await
            .unwrap(),
        Some("user_a".to_string())
    );
    oauth::link(db, "users_id", "google", "sub-1", "user_b")
        .await
        .unwrap();
    assert_eq!(
        oauth::linked(db, "users_id", "google", "sub-1")
            .await
            .unwrap(),
        Some("user_b".to_string())
    );
    // Another provider is another identity.
    assert!(
        oauth::linked(db, "users_id", "github", "sub-1")
            .await
            .unwrap()
            .is_none()
    );
}
