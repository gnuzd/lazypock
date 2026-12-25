//! Live test for end-user auth: sign-up, sign-in, session, refresh, sign-out, and the
//! two emailed-token flows, all through the router.
//!
//! Needs a Postgres to play with and empties `public`, so point it at a scratch
//! database:
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test auth
//! ```
//!
//! Without a reachable database the test reports and passes, so `cargo test`
//! still works on a machine that has no Postgres. Every test here empties `public`,
//! so they share one database only if run one at a time:
//! `cargo test -p lazypock-api --test auth -- --test-threads=1`.

use argon2::password_hash::PasswordHasher;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use lazypock_api::device::Auth;
use lazypock_api::{AppState, router};
use lazypock_core::Config;
use lazypock_core::log::{LogFormat, LogLevel};
use lazypock_db::auth as db_auth;
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::{
    Collection, CollectionType, Field, FieldType, Ident, RequestContext, Rules, SchemaStore,
    migrate, records, settings,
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
async fn an_end_user_can_sign_up_sign_in_and_reset_a_password() {
    let _serial = serial().await;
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
    let mut users = Collection::new("users", CollectionType::Auth).unwrap();
    users.fields = vec![Field::new("name", FieldType::Text).unwrap()];
    let users = schemas.create(&users).await.unwrap();
    // Anyone may register; only a signed-in user may read the collection, and only of
    // their own row may they change anything.
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({
                "createRule": "",
                "listRule": "@request.auth.id != ''",
                "viewRule": "@request.auth.id != ''",
                "updateRule": "@request.auth.id = id",
                "deleteRule": "@request.auth.id = id",
            })),
        )
        .await
        .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-auth-{}", std::process::id()));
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

    // Sign-up: a create with a password, answered with the record and no credential.
    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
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
    assert_eq!(signed_up.body["data"]["name"], json!("Ada"));
    assert!(signed_up.body.to_string().find("password_hash").is_none());
    let ada = signed_up.body["data"]["id"].as_str().unwrap().to_string();

    // The same address cannot be registered twice.
    let duplicate = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "ADA@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
        })),
        None,
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);

    // A mismatched confirmation is refused before anything is written.
    let mismatch = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "grace@example.test",
            "password": "correct horse",
            "passwordConfirm": "wrong horse",
        })),
        None,
    )
    .await;
    assert_eq!(mismatch.status, StatusCode::BAD_REQUEST);

    // A second account, for the rules below.
    let grace = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "grace@example.test",
            "password": "another horse",
            "name": "Grace",
        })),
        None,
    )
    .await;
    assert_eq!(grace.status, StatusCode::OK);
    let grace = grace.body["data"]["id"].as_str().unwrap().to_string();

    // Sign-in: the wrong password and an unknown address answer the same.
    let wrong = sign_in(&app, "ada@example.test", "correct hors").await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let unknown = sign_in(&app, "nobody@example.test", "correct horse").await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);

    let signed_in = sign_in(&app, "ada@example.test", "correct horse").await;
    assert_eq!(signed_in.status, StatusCode::OK);
    let token = signed_in.body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(signed_in.body["data"]["record"]["id"], json!(ada));
    // A browser keeps the token as a cookie it cannot script.
    let cookie = signed_in.cookie.expect("a sign-in sets a cookie");
    assert!(cookie.contains("HttpOnly"), "{cookie}");
    assert!(cookie.contains("SameSite=Lax"), "{cookie}");

    // The session names the record.
    let session = call(
        &app,
        "GET",
        "/api/collections/users/auth-session",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body["data"]["record"]["id"], json!(ada));
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            None
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );

    // Using a session slides its deadline out by the full TTL, so an active user never
    // expires; an already-expired one is not resurrected.
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let hash = lazypock_api::auth::session::hash(&token);
    conn.execute(
        "update _sessions set expires_at = now() + interval '1 second' where token_hash = $1",
        &[&hash],
    )
    .await
    .unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&token)
        )
        .await
        .status,
        StatusCode::OK
    );
    let left: i64 = conn
        .query_one(
            "select extract(epoch from expires_at - now())::bigint from _sessions \
             where token_hash = $1",
            &[&hash],
        )
        .await
        .unwrap()
        .get(0);
    // The full 30 days, less the fraction of a second this test just took.
    assert!(
        left > 29 * 24 * 3600,
        "only {left}s left: the session did not slide"
    );

    let died = "a session that ran out";
    let dead = lazypock_api::auth::session::hash(died);
    conn.execute(
        "insert into _sessions (id, collection_id, user_id, token_hash, family_id, expires_at) \
         values ($1, (select collection_id from _sessions where token_hash = $2), $3, $4, \
                 'expired-test', now() - interval '1 hour')",
        &[&lazypock_core::id::new_id(), &hash, &ada, &dead],
    )
    .await
    .unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(died)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    let stale: i32 = conn
        .query_one(
            "select (expires_at < now() - interval '30 minutes')::int from _sessions \
             where token_hash = $1",
            &[&dead],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(stale, 1, "an expired session must stay expired");
    drop(conn);

    // Signed in, the list rule lets this account see the collection.
    let listed = call(
        &app,
        "GET",
        "/api/collections/users/records",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.body["data"]["totalItems"], json!(2));
    // Anonymous, the rule admits no row: the list is empty rather than refused, the
    // same way a single hidden row is a 404.
    let anonymous = call(&app, "GET", "/api/collections/users/records", None, None).await;
    assert_eq!(anonymous.status, StatusCode::OK);
    assert_eq!(anonymous.body["data"]["totalItems"], json!(0));

    // `@request.auth.id = id`: own row yes, someone else's no.
    let own = call(
        &app,
        "PATCH",
        &format!("/api/collections/users/records/{ada}"),
        Some(json!({"name": "Ada L."})),
        Some(&token),
    )
    .await;
    assert_eq!(own.status, StatusCode::OK);
    assert_eq!(own.body["data"]["name"], json!("Ada L."));
    let other = call(
        &app,
        "PATCH",
        &format!("/api/collections/users/records/{grace}"),
        Some(json!({"name": "not mine"})),
        Some(&token),
    )
    .await;
    assert_eq!(other.status, StatusCode::NOT_FOUND);

    // Refresh rotates the token: the presented one stops working.
    let refreshed = call(
        &app,
        "POST",
        "/api/collections/users/auth-refresh",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(refreshed.status, StatusCode::OK);
    let fresh = refreshed.body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(fresh, token);
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&token)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );

    // Sign-out ends the session for good.
    let signed_out = call(
        &app,
        "POST",
        "/api/collections/users/auth-sign-out",
        None,
        Some(&fresh),
    )
    .await;
    assert_eq!(signed_out.status, StatusCode::NO_CONTENT);
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&fresh)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );

    // Requesting a reset answers the same for a known and an unknown address.
    for email in ["ada@example.test", "nobody@example.test"] {
        let asked = call(
            &app,
            "POST",
            "/api/collections/users/auth-request-password-reset",
            Some(json!({ "email": email })),
            None,
        )
        .await;
        assert_eq!(asked.status, StatusCode::NO_CONTENT);
    }

    // The mail is off in this test, so the token is minted here; the confirm half is
    // what the endpoint must get right.
    let reset = "reset-token-for-the-test";
    db_auth::issue_otp(
        &db,
        &users.id,
        &ada,
        db_auth::PASSWORD_RESET,
        &lazypock_api::auth::session::hash(reset),
        "ada@example.test",
        24 * 3600,
    )
    .await
    .unwrap();
    let confirmed = call(
        &app,
        "POST",
        "/api/collections/users/auth-confirm-password-reset",
        Some(json!({
            "token": reset,
            "password": "a brand new horse",
            "passwordConfirm": "a brand new horse",
        })),
        None,
    )
    .await;
    assert_eq!(confirmed.status, StatusCode::NO_CONTENT);
    // Spent, so a second attempt fails.
    let replay = call(
        &app,
        "POST",
        "/api/collections/users/auth-confirm-password-reset",
        Some(json!({
            "token": reset,
            "password": "another horse entirely",
            "passwordConfirm": "another horse entirely",
        })),
        None,
    )
    .await;
    assert_eq!(replay.status, StatusCode::BAD_REQUEST);

    // The old password is gone, the new one works.
    assert_eq!(
        sign_in(&app, "ada@example.test", "correct horse")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        sign_in(&app, "ada@example.test", "a brand new horse")
            .await
            .status,
        StatusCode::OK
    );

    // A verification token from another flow cannot reset a password, and vice versa.
    let wrong_flow = "verification-token-for-the-test";
    db_auth::issue_otp(
        &db,
        &users.id,
        &ada,
        db_auth::VERIFICATION,
        &lazypock_api::auth::session::hash(wrong_flow),
        "ada@example.test",
        24 * 3600,
    )
    .await
    .unwrap();
    let refused = call(
        &app,
        "POST",
        "/api/collections/users/auth-confirm-password-reset",
        Some(json!({
            "token": wrong_flow,
            "password": "yet another horse",
            "passwordConfirm": "yet another horse",
        })),
        None,
    )
    .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    // Verifying an address marks the record, and only that flow spends the token.
    let verified = call(
        &app,
        "POST",
        "/api/collections/users/auth-confirm-verification",
        Some(json!({ "token": wrong_flow })),
        None,
    )
    .await;
    assert_eq!(verified.status, StatusCode::NO_CONTENT);
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let rows = conn
        .query_typed(
            "select \"verified\" from \"users\" where \"id\" = $1::text",
            &[(&ada, tokio_postgres::types::Type::TEXT)],
        )
        .await
        .unwrap();
    assert!(rows.first().unwrap().get::<_, bool>(0));
    drop(conn);

    // An unknown collection is a 404, like anywhere else.
    let missing = call(
        &app,
        "POST",
        "/api/collections/nope/auth-with-password",
        Some(json!({"email": "ada@example.test", "password": "a brand new horse"})),
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    // The Studio creates an account as the owner, with an email and no password: a
    // password is only ever set by the account holder, by signing up or by resetting.
    let invited = records::create_as(
        &db,
        &users,
        &RequestContext::owner(),
        &json!({"email": "invited@example.test"}),
        &[],
    )
    .await
    .unwrap();
    assert_eq!(invited["email"], "invited@example.test");
    assert!(invited.get("password_hash").is_none());

    // The two switches an admin owns: the owner sees and sets them, a client cannot.
    let invited_id = invited["id"].as_str().unwrap();
    let verified = records::update_as(
        &db,
        &users,
        &RequestContext::owner(),
        invited_id,
        &json!({"verified": true, "emailVisibility": true}),
        &[],
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(verified["verified"], true);
    assert_eq!(verified["emailVisibility"], true);
    let self_served = records::create_as(
        &db,
        &users,
        &RequestContext::anonymous(),
        &json!({"email": "sneaky@example.test", "verified": true}),
        &[],
    )
    .await;
    let refused = match self_served {
        Ok(_) => panic!("a client must not set `verified`"),
        Err(e) => e.to_string(),
    };
    assert!(refused.contains("not a field you can set"), "{refused}");

    // The collection's switches close a door each, without touching its rules.
    let users_ident = Ident::new("users").unwrap();
    schemas
        .set_options(&users_ident, &json!({"allowSignup": false}))
        .await
        .unwrap();
    let closed = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "newcomer@example.test",
            "password": "another horse",
            "passwordConfirm": "another horse",
        })),
        None,
    )
    .await;
    assert_eq!(closed.status, StatusCode::FORBIDDEN);

    schemas
        .set_options(&users_ident, &json!({"allowPasswordReset": false}))
        .await
        .unwrap();
    let asked = call(
        &app,
        "POST",
        "/api/collections/users/auth-request-password-reset",
        Some(json!({"email": "grace@example.test"})),
        None,
    )
    .await;
    assert_eq!(asked.status, StatusCode::FORBIDDEN);
    let confirmed = call(
        &app,
        "POST",
        "/api/collections/users/auth-confirm-password-reset",
        Some(json!({
            "token": "any-token",
            "password": "another horse",
            "passwordConfirm": "another horse",
        })),
        None,
    )
    .await;
    assert_eq!(confirmed.status, StatusCode::FORBIDDEN);

    // Too many failures for one address is a 429, and it holds even for the right
    // password: the block is on the address, not on the attempt.
    let mut last = StatusCode::OK;
    for _ in 0..12 {
        last = sign_in(&app, "ada@example.test", "wrong horse")
            .await
            .status;
        if last == StatusCode::TOO_MANY_REQUESTS {
            break;
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        sign_in(&app, "ada@example.test", "a brand new horse")
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
    // Another account is untouched: the counter is per address, not per node.
    assert_eq!(
        sign_in(&app, "grace@example.test", "another horse")
            .await
            .status,
        StatusCode::OK
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn a_mailed_code_signs_a_user_in_without_a_password() {
    let _serial = serial().await;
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
    let users = Collection::new("users", CollectionType::Auth).unwrap();
    let users = schemas.create(&users).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-otp-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({ "email": "ada@example.test", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let ada = signed_up.body["data"]["id"].as_str().unwrap().to_string();

    // A known and an unknown address answer the same way: no enumeration.
    for email in ["ada@example.test", "nobody@example.test"] {
        let asked = call(
            &app,
            "POST",
            "/api/collections/users/auth-request-otp",
            Some(json!({ "email": email })),
            None,
        )
        .await;
        assert_eq!(asked.status, StatusCode::NO_CONTENT);
    }

    // The mailed code is stored only as a hash, so the test plants one the way
    // `request_otp` does rather than trying to read it back.
    let code = "ABCDEF123456";
    db_auth::issue_otp(
        &db,
        &users.id,
        &ada,
        db_auth::AUTH_OTP,
        &lazypock_api::auth::session::hash(code),
        "ada@example.test",
        60 * 60,
    )
    .await
    .unwrap();

    // Case, spaces and dashes are ignored: the code is typed off a screen.
    let signed_in = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-otp",
        Some(json!({ "code": "abcdef-123456" })),
        None,
    )
    .await;
    assert_eq!(signed_in.status, StatusCode::OK);
    assert_eq!(signed_in.body["data"]["record"]["id"], json!(ada));
    let token = signed_in.body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(signed_in.cookie.is_some());

    // One sign-in per code, and a wrong code is a 401 with no hint.
    for code in [code, "000000000000"] {
        let again = call(
            &app,
            "POST",
            "/api/collections/users/auth-with-otp",
            Some(json!({ "code": code })),
            None,
        )
        .await;
        assert_eq!(again.status, StatusCode::UNAUTHORIZED);
    }

    let session = call(
        &app,
        "GET",
        "/api/collections/users/auth-session",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body["data"]["record"]["id"], json!(ada));

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn a_second_factor_stands_between_the_password_and_the_session() {
    let _serial = serial().await;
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
    let users = Collection::new("users", CollectionType::Auth).unwrap();
    let created = schemas.create(&users).await.unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-mfa-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({ "email": "ada@example.test", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let token = sign_in(&app, "ada@example.test", "correct horse")
        .await
        .body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();

    // Enrol: a secret and a URI, not yet armed.
    let enrolled = call(
        &app,
        "POST",
        "/api/collections/users/auth-mfa-enroll",
        None,
        Some(&token),
    )
    .await;
    assert_eq!(enrolled.status, StatusCode::OK);
    let secret = enrolled.body["data"]["secret"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        enrolled.body["data"]["uri"]
            .as_str()
            .unwrap()
            .contains(&secret)
    );

    // A wrong code does not arm it.
    let wrong = call(
        &app,
        "POST",
        "/api/collections/users/auth-mfa-confirm",
        Some(json!({ "code": "000000" })),
        Some(&token),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);

    let confirmed = call(
        &app,
        "POST",
        "/api/collections/users/auth-mfa-confirm",
        Some(json!({ "code": code(&secret, 0) })),
        Some(&token),
    )
    .await;
    assert_eq!(confirmed.status, StatusCode::OK);
    let recovery: Vec<String> =
        serde_json::from_value(confirmed.body["data"]["recoveryCodes"].clone()).unwrap();
    assert_eq!(recovery.len(), 10);

    // The password alone now buys a challenge, not a session.
    let challenged = sign_in(&app, "ada@example.test", "correct horse").await;
    assert_eq!(challenged.status, StatusCode::OK);
    assert!(challenged.body["data"]["token"].is_null());
    let mfa = |body: &Value| body["data"]["mfaToken"].as_str().unwrap().to_string();

    // A wrong code spends the challenge: sign in again for another try.
    let mut mfa_token = mfa(&challenged.body);
    let bad = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-mfa",
        Some(json!({ "mfaToken": mfa_token, "code": "000000" })),
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    let replay = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-mfa",
        Some(json!({ "mfaToken": mfa_token, "code": code(&secret, 0) })),
        None,
    )
    .await;
    assert_eq!(replay.status, StatusCode::UNAUTHORIZED);

    // The right code, typed with a dash and in lower case, buys the session.
    mfa_token = mfa(&sign_in(&app, "ada@example.test", "correct horse")
        .await
        .body);
    let good = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-mfa",
        Some(json!({ "mfaToken": mfa_token, "code": code(&secret, 0).to_lowercase() })),
        None,
    )
    .await;
    assert_eq!(good.status, StatusCode::OK);
    let session = good.body["data"]["token"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&session)
        )
        .await
        .body["data"]["record"]["email"],
        json!("ada@example.test")
    );

    // A mailed sign-in code cannot skip the factor either.
    db_auth::issue_otp(
        &db,
        &created.id,
        signed_up.body["data"]["id"].as_str().unwrap(),
        db_auth::AUTH_OTP,
        &lazypock_api::auth::session::hash("ABCDEF123456"),
        "ada@example.test",
        60 * 60,
    )
    .await
    .unwrap();
    let by_code = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-otp",
        Some(json!({ "code": "ABCDEF123456" })),
        None,
    )
    .await;
    assert_eq!(by_code.status, StatusCode::OK);
    assert!(by_code.body["data"]["token"].is_null());
    assert!(by_code.body["data"]["mfaToken"].is_string());

    // A recovery code works once.
    let first = mfa(&sign_in(&app, "ada@example.test", "correct horse")
        .await
        .body);
    let recovered = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-mfa",
        Some(json!({ "mfaToken": first, "code": recovery[0].to_lowercase() })),
        None,
    )
    .await;
    assert_eq!(recovered.status, StatusCode::OK);
    let second = mfa(&sign_in(&app, "ada@example.test", "correct horse")
        .await
        .body);
    let spent = call(
        &app,
        "POST",
        "/api/collections/users/auth-with-mfa",
        Some(json!({ "mfaToken": second, "code": recovery[0] })),
        None,
    )
    .await;
    assert_eq!(spent.status, StatusCode::UNAUTHORIZED);

    // Turning it off needs the password, and then the password alone signs in.
    let no_password = call(
        &app,
        "POST",
        "/api/collections/users/auth-mfa-disable",
        Some(json!({ "password": "wrong horse" })),
        Some(&session),
    )
    .await;
    assert_eq!(no_password.status, StatusCode::UNAUTHORIZED);
    let disabled = call(
        &app,
        "POST",
        "/api/collections/users/auth-mfa-disable",
        Some(json!({ "password": "correct horse" })),
        Some(&session),
    )
    .await;
    assert_eq!(disabled.status, StatusCode::NO_CONTENT);
    let plain = sign_in(&app, "ada@example.test", "correct horse").await;
    assert!(plain.body["data"]["token"].is_string());

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn an_oauth2_sign_in_starts_with_a_state_and_a_pkce_challenge() {
    let _serial = serial().await;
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
    let users = Collection::new("users", CollectionType::Auth).unwrap();
    schemas.create(&users).await.unwrap();

    let mut providers = std::collections::BTreeMap::new();
    providers.insert(
        "google".to_string(),
        settings::ProviderSettings {
            client_id: "client-abc".into(),
            client_secret: "shh".into(),
            ..Default::default()
        },
    );
    settings::set_oauth2(&db, &settings::Oauth2Settings { providers })
        .await
        .unwrap();

    let dir = std::env::temp_dir().join(format!("lazypock-api-oauth-{}", std::process::id()));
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
    state.cors.set(vec!["https://app.test".into()]);
    let app = router(&state.cors).with_state(state);

    // An unknown provider, and an origin the CORS list does not allow, are refused
    // before anything is stored.
    let unknown = call(
        &app,
        "GET",
        "/api/collections/users/auth-oauth2/gitlab?redirect=https%3A%2F%2Fapp.test",
        None,
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::BAD_REQUEST);
    let elsewhere = call(
        &app,
        "GET",
        "/api/collections/users/auth-oauth2/google?redirect=https%3A%2F%2Fevil.test",
        None,
        None,
    )
    .await;
    assert_eq!(elsewhere.status, StatusCode::BAD_REQUEST);

    let started = call(
        &app,
        "GET",
        "/api/collections/users/auth-oauth2/google?redirect=https%3A%2F%2Fapp.test",
        None,
        None,
    )
    .await;
    assert_eq!(started.status, StatusCode::FOUND);
    let location = started.location.clone().unwrap();
    assert!(
        location.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"),
        "{location}"
    );
    assert!(location.contains("client_id=client-abc"), "{location}");
    assert!(
        location.contains("code_challenge_method=S256"),
        "{location}"
    );
    assert!(
        location.contains(
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A8000%2Fapi%2Foauth2%2Fgoogle%2Fcallback"
        ),
        "{location}"
    );
    // The verifier stays on the server; only its challenge goes out.
    assert!(!location.contains("verifier"), "{location}");
    let state_token = location
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    assert_eq!(state_token.len(), 64);

    // The callback spends that state once; an unknown one lands nowhere.
    let expired = call(
        &app,
        "GET",
        "/api/oauth2/google/callback?state=nope&code=x",
        None,
        None,
    )
    .await;
    assert_eq!(expired.status, StatusCode::BAD_REQUEST);

    // A provider error is carried back to the app origin in the fragment.
    let refused = call(
        &app,
        "GET",
        &format!("/api/oauth2/google/callback?state={state_token}&error=access_denied"),
        None,
        None,
    )
    .await;
    assert_eq!(refused.status, StatusCode::FOUND);
    let location = refused.location.clone().unwrap();
    assert!(
        location.starts_with("https://app.test#error=access_denied"),
        "{location}"
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// TOTP, written out again here: RFC 6238 with SHA-1, six digits. Deliberately not
/// calling `auth::totp`, so the test is not the implementation agreeing with itself.
fn code(secret: &str, offset_steps: i64) -> String {
    use hmac::{Hmac, Mac};

    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut key = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for c in secret.chars() {
        let value = alphabet
            .iter()
            .position(|b| *b as char == c.to_ascii_uppercase())
            .unwrap() as u32;
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            key.push((buffer >> bits) as u8);
        }
    }

    let step = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 30;
    let counter = (step as i64 + offset_steps) as u64;
    let mut mac = <Hmac<sha1::Sha1> as Mac>::new_from_slice(&key).unwrap();
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = u32::from_be_bytes([
        digest[offset],
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]) & 0x7fff_ffff;
    format!("{:06}", binary % 1_000_000)
}

#[tokio::test]
async fn a_replayed_refresh_token_revokes_the_family_and_no_session_outlives_it() {
    let _serial = serial().await;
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
    schemas
        .create(&Collection::new("users", CollectionType::Auth).unwrap())
        .await
        .unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("lazypock-api-reuse-{}", std::process::id()));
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

    let created = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({ "email": "ada@example.test", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(created.status, StatusCode::OK);
    let first = sign_in(&app, "ada@example.test", "correct horse").await;
    let first = first.body["data"]["token"].as_str().unwrap().to_string();
    let renewed = call(
        &app,
        "POST",
        "/api/collections/users/auth-refresh",
        None,
        Some(&first),
    )
    .await;
    assert_eq!(renewed.status, StatusCode::OK, "{:?}", renewed.body);
    let renewed = renewed.body["data"]["token"].as_str().unwrap().to_string();

    // A single replay inside the grace window is two tabs refreshing at once: the old
    // token is refused, the new one keeps working.
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/collections/users/auth-refresh",
            None,
            Some(&first)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&renewed)
        )
        .await
        .status,
        StatusCode::OK
    );

    // The same replay once the rotation is older than the window is a theft: the whole
    // family goes, the honest token with it.
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let hash = lazypock_api::auth::session::hash(&first);
    conn.execute(
        "update _sessions set rotated_at = now() - interval '1 minute' where token_hash = $1",
        &[&hash],
    )
    .await
    .unwrap();
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/collections/users/auth-refresh",
            None,
            Some(&first)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    let burned: i32 = conn
        .query_one(
            "select count(*)::int from _sessions \
             where token_hash = $1 and revoked_at is not null",
            &[&lazypock_api::auth::session::hash(&renewed)],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(burned, 1, "the replayed token must revoke its family");

    // Sliding expiry stops at the family's absolute end: a session 89 days old cannot be
    // pushed out to 30 days from now.
    let fresh = sign_in(&app, "ada@example.test", "correct horse").await;
    let fresh = fresh.body["data"]["token"].as_str().unwrap().to_string();
    let hash = lazypock_api::auth::session::hash(&fresh);
    conn.execute(
        "update _sessions set family_started = now() - interval '89 days', \
                expires_at = now() + interval '1 minute' where token_hash = $1",
        &[&hash],
    )
    .await
    .unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&fresh)
        )
        .await
        .status,
        StatusCode::OK
    );
    let past_the_end: i32 = conn
        .query_one(
            "select (expires_at > family_started + interval '90 days')::int \
             from _sessions where token_hash = $1",
            &[&hash],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(past_the_end, 0, "a session slid past the family ceiling");

    // And a family past that ceiling is dead even though it was used a minute ago.
    conn.execute(
        "update _sessions set family_started = now() - interval '91 days' where token_hash = $1",
        &[&hash],
    )
    .await
    .unwrap();
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&fresh)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    // `0` turns the ceiling off: the idle timeout is the only limit again.
    assert!(
        db_auth::session(&db, &hash, 0).await.unwrap().is_some(),
        "max_days = 0 must not reject an old family"
    );

    // Signing out ends one session, not the account's others.
    let one = sign_in(&app, "ada@example.test", "correct horse").await;
    let one = one.body["data"]["token"].as_str().unwrap().to_string();
    let two = sign_in(&app, "ada@example.test", "correct horse").await;
    let two = two.body["data"]["token"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/collections/users/auth-sign-out",
            None,
            Some(&one)
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&one)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            "GET",
            "/api/collections/users/auth-session",
            None,
            Some(&two)
        )
        .await
        .status,
        StatusCode::OK
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A header is a claim until the hop that sent it is a known proxy: a direct caller
/// cannot write an address into its own session row.
#[tokio::test]
async fn a_forged_forwarded_header_does_not_name_the_client() {
    let _serial = serial().await;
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
    schemas
        .create(&Collection::new("users", CollectionType::Auth).unwrap())
        .await
        .unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("lazypock-api-forward-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "ada@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
        })),
        None,
    )
    .await;
    let ada = signed_up.body["data"]["id"].as_str().unwrap().to_string();

    let signed_in = call_with(
        &app,
        "POST",
        "/api/collections/users/auth-with-password",
        Some(json!({ "email": "ada@example.test", "password": "correct horse" })),
        None,
        &[
            ("x-forwarded-for", "1.2.3.4"),
            ("x-forwarded-proto", "https"),
        ],
    )
    .await;
    assert_eq!(signed_in.status, StatusCode::OK);

    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let ip: Option<String> = conn
        .query_one("select ip from _sessions where user_id = $1::text", &[&ada])
        .await
        .unwrap()
        .get(0);
    assert_eq!(ip, None, "a forged x-forwarded-for must not be recorded");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The account's own password is the price of changing it, and a changed (or removed)
/// password ends every other session the account had.
#[tokio::test]
async fn changing_a_password_ends_the_other_sessions() {
    let _serial = serial().await;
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
    schemas
        .create(&Collection::new("users", CollectionType::Auth).unwrap())
        .await
        .unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({
                "createRule": "",
                "viewRule": "@request.auth.id != ''",
                "updateRule": "@request.auth.id = id",
                "deleteRule": "@request.auth.id = id",
            })),
        )
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("lazypock-api-change-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "ada@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
        })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let ada = signed_up.body["data"]["id"].as_str().unwrap().to_string();
    let path = format!("/api/collections/users/records/{ada}");
    let one = sign_in(&app, "ada@example.test", "correct horse").await;
    let one = one.body["data"]["token"].as_str().unwrap().to_string();
    let two = sign_in(&app, "ada@example.test", "correct horse").await;
    let two = two.body["data"]["token"].as_str().unwrap().to_string();
    let session = |token: String| {
        let app = app.clone();
        async move {
            call(
                &app,
                "GET",
                "/api/collections/users/auth-session",
                None,
                Some(&token),
            )
            .await
            .status
        }
    };

    // A stolen session must not be enough: the current password is the price.
    let wrong = call(
        &app,
        "PATCH",
        &path,
        Some(json!({
            "password": "a flight of dragons",
            "passwordConfirm": "a flight of dragons",
            "oldPassword": "wrong horse",
        })),
        Some(&one),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    // The same generic answer sign-in gives, so nothing leaks about the account.
    assert_eq!(
        wrong.body["message"],
        json!("unauthorized: invalid email or password")
    );
    assert_eq!(session(two.clone()).await, StatusCode::OK);

    let missing = call(
        &app,
        "PATCH",
        &path,
        Some(json!({
            "password": "a flight of dragons",
            "passwordConfirm": "a flight of dragons",
        })),
        Some(&one),
    )
    .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let changed = call(
        &app,
        "PATCH",
        &path,
        Some(json!({
            "password": "a flight of dragons",
            "passwordConfirm": "a flight of dragons",
            "oldPassword": "correct horse",
        })),
        Some(&one),
    )
    .await;
    assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.body);
    // The session that changed the password survives, the other one does not.
    assert_eq!(session(one.clone()).await, StatusCode::OK);
    assert_eq!(session(two.clone()).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        sign_in(&app, "ada@example.test", "correct horse")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        sign_in(&app, "ada@example.test", "a flight of dragons")
            .await
            .status,
        StatusCode::OK
    );

    // An edit that does not touch the password leaves the sessions alone.
    assert_eq!(
        call(
            &app,
            "PATCH",
            &path,
            Some(json!({ "email": "ada@example.test" })),
            Some(&one),
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(session(one.clone()).await, StatusCode::OK);

    // Deleting the account ends what is left of them.
    assert_eq!(
        call(&app, "DELETE", &path, None, Some(&one)).await.status,
        StatusCode::OK
    );
    assert_eq!(session(one.clone()).await, StatusCode::UNAUTHORIZED);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn dead_sessions_are_purged_and_the_touch_is_throttled() {
    let _serial = serial().await;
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
    schemas
        .create(&Collection::new("users", CollectionType::Auth).unwrap())
        .await
        .unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({
                "createRule": "",
                "listRule": "@request.auth.id != ''",
            })),
        )
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("lazypock-api-purge-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "ada@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
        })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let signed_in = sign_in(&app, "ada@example.test", "correct horse").await;
    assert_eq!(signed_in.status, StatusCode::OK);
    let token = signed_in.body["data"]["token"]
        .as_str()
        .unwrap()
        .to_string();

    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let list = "/api/collections/users/records";
    // A deadline near its end is slid out; a burst inside the window writes once.
    conn.execute(
        "update _sessions set expires_at = now() + interval '1 minute'",
        &[],
    )
    .await
    .unwrap();
    assert_eq!(
        call(&app, "GET", list, None, Some(&token)).await.status,
        StatusCode::OK
    );
    let slid: String = conn
        .query_one("select expires_at::text from _sessions", &[])
        .await
        .unwrap()
        .get(0);
    assert!(
        conn.query_one(
            "select expires_at > now() + interval '20 days' from _sessions",
            &[]
        )
        .await
        .unwrap()
        .get::<_, bool>(0),
        "a session near its end is slid out"
    );
    assert_eq!(
        call(&app, "GET", list, None, Some(&token)).await.status,
        StatusCode::OK
    );
    let unchanged: String = conn
        .query_one("select expires_at::text from _sessions", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(unchanged, slid, "a second request does not write again");

    // An expired session, and a revoked one past the grace period, are swept; the
    // live one stays.
    conn.execute(
        "insert into _sessions (id, collection_id, user_id, token_hash, family_id, expires_at, created) \
         values ('old', 'c', 'u', 'old-hash', 'f', now() - interval '4 days', now() - interval '9 days'), \
                ('revoked', 'c', 'u', 'revoked-hash', 'f', now() + interval '1 day', now() - interval '9 days')",
        &[],
    )
    .await
    .unwrap();
    conn.execute(
        "update _sessions set revoked_at = now() - interval '4 days' where id = 'revoked'",
        &[],
    )
    .await
    .unwrap();
    let removed = db_auth::purge_expired(&db).await.unwrap();
    assert!(removed >= 2, "both dead rows must go: {removed}");
    let ids: Vec<String> = conn
        .query("select id from _sessions", &[])
        .await
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    assert_eq!(ids.len(), 1, "only the live session survives: {ids:?}");
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_weak_password_hash_is_replaced_on_the_next_sign_in() {
    let _serial = serial().await;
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
    schemas
        .create(&Collection::new("users", CollectionType::Auth).unwrap())
        .await
        .unwrap();
    schemas
        .set_rules(
            &Ident::new("users").unwrap(),
            &rules(json!({ "createRule": "" })),
        )
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("lazypock-api-upgrade-{}", std::process::id()));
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

    let signed_up = call(
        &app,
        "POST",
        "/api/collections/users/records",
        Some(json!({
            "email": "ada@example.test",
            "password": "correct horse",
            "passwordConfirm": "correct horse",
        })),
        None,
    )
    .await;
    assert_eq!(signed_up.status, StatusCode::OK);
    let id = signed_up.body["data"]["id"].as_str().unwrap().to_string();

    // A hash from before the parameters were pinned: 8 MiB, one pass.
    let weak = argon2::Argon2::new(
        argon2::Algorithm::Argon2id,
        argon2::Version::V0x13,
        argon2::Params::new(8 * 1024, 1, 1, None).unwrap(),
    )
    .hash_password(b"correct horse")
    .unwrap()
    .to_string();
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    conn.execute(
        "update \"users\" set \"password_hash\" = $1 where \"id\" = $2",
        &[&weak, &id],
    )
    .await
    .unwrap();
    drop(conn);

    // A wrong password must not rewrite the row.
    assert_eq!(
        sign_in(&app, "ada@example.test", "wrong horse")
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let conn = match db.conn().await {
        Ok(conn) => conn,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };
    let stored: String = conn
        .query_one(
            "select \"password_hash\" from \"users\" where \"id\" = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(stored, weak);

    // The right one replaces it with a hash at the pinned parameters and still signs in.
    assert_eq!(
        sign_in(&app, "ada@example.test", "correct horse")
            .await
            .status,
        StatusCode::OK
    );
    let stored: String = conn
        .query_one(
            "select \"password_hash\" from \"users\" where \"id\" = $1",
            &[&id],
        )
        .await
        .unwrap()
        .get(0);
    assert_ne!(stored, weak, "the weak hash must be replaced");
    assert!(stored.contains("m=65536,t=3,p=1"), "{stored}");
    let _ = std::fs::remove_dir_all(&dir);
}

async fn sign_in(app: &Router, email: &str, password: &str) -> Answer {
    call(
        app,
        "POST",
        "/api/collections/users/auth-with-password",
        Some(json!({ "email": email, "password": password })),
        None,
    )
    .await
}

/// The tests share one database, and each starts by dropping `public`. Run them one
/// at a time even when the harness is parallel; `tokio`'s mutex because the guard is
/// held across every await in the test.
async fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    LOCK.lock().await
}

struct Answer {
    status: StatusCode,
    body: Value,
    cookie: Option<String>,
    location: Option<String>,
}

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
) -> Answer {
    call_with(app, method, path, body, token, &[]).await
}

async fn call_with(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    token: Option<&str>,
    headers: &[(&str, &str)],
) -> Answer {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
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
    let cookie = cookie(response.headers());
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    Answer {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        cookie,
        location,
    }
}

fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}
