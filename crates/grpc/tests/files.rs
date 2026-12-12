//! Live test for the file RPCs: enroll a device, then upload, list and read back a
//! file — including one larger than the 4 MiB gRPC default.
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-grpc --test files
//! ```
//!
//! Without a reachable database the test reports and passes, as the others do.

use ed25519_dalek::{Signer, SigningKey};
use lazypock_api::AppState;
use lazypock_api::device::Auth;
use lazypock_api::files::MAX_UPLOAD;
use lazypock_core::Config;
use lazypock_core::log::{LogFormat, LogLevel};
use lazypock_db::pool::{Db, DbOptions};
use lazypock_db::{SchemaStore, migrate};
use lazypock_grpc::StudioSvc;
use lazypock_grpc::pb;
use lazypock_grpc::pb::studio_client::StudioClient;
use lazypock_grpc::pb::studio_server::StudioServer;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::Request;
use tonic::metadata::MetadataValue;
use tonic::transport::Server;

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

/// A 1x1 PNG: enough for `probe` to find a size, small enough to inline.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

#[tokio::test]
async fn a_file_round_trips_over_grpc() {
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

    let dir = std::env::temp_dir().join(format!("lazypock-grpc-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let auth = Auth::load(dir.join("devices.json")).unwrap();
    let setup_token = auth.setup_token().expect("a fresh install mints one");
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
        auth,
        db.clone(),
        SchemaStore::new(db.clone()),
    );

    // The real server, on a port the OS picks.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let limit = MAX_UPLOAD + 4096;
    tokio::spawn(async move {
        Server::builder()
            .add_service(StudioServer::new(StudioSvc::new(state)).max_decoding_message_size(limit))
            .serve_with_incoming(TcpListenerStream::new(listener))
            .await
            .unwrap();
    });

    let mut client = StudioClient::connect(api.clone())
        .await
        .unwrap()
        .max_decoding_message_size(limit)
        .max_encoding_message_size(limit);

    // Enroll this test device, then sign in with its key.
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let public_key = hex::encode(key.verifying_key().to_bytes());
    let device = client
        .enroll(pb::EnrollRequest {
            setup_token,
            public_key,
            device_name: "test".into(),
        })
        .await
        .unwrap()
        .into_inner();
    let nonce = client
        .nonce(pb::NonceRequest {
            device_id: device.device_id.clone(),
        })
        .await
        .unwrap()
        .into_inner();
    // The same message the app signs: nonce, url, timestamp.
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let message = format!("{}\n{api}\n{timestamp}", nonce.nonce);
    let session = client
        .session(pb::SessionRequest {
            device_id: device.device_id,
            nonce: nonce.nonce,
            url: api.clone(),
            timestamp,
            signature: hex::encode(key.sign(message.as_bytes()).to_bytes()),
        })
        .await
        .unwrap()
        .into_inner();
    let bearer: MetadataValue<tonic::metadata::Ascii> =
        format!("Bearer {}", session.token).parse().unwrap();
    fn authed<T>(message: T, bearer: &MetadataValue<tonic::metadata::Ascii>) -> Request<T> {
        let mut request = Request::new(message);
        request
            .metadata_mut()
            .insert("authorization", bearer.clone());
        request
    }

    // The library is empty until something is uploaded.
    let page = client
        .list_files(authed(
            pb::ListFilesRequest {
                page: 1,
                per_page: 60,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(page.total_items, 0);

    let upload = authed(
        pb::UploadFileRequest {
            filename: "photo.png".into(),
            mime_type: "image/png".into(),
            data: PNG.to_vec(),
        },
        &bearer,
    );
    let file = client.upload_file(upload).await.unwrap().into_inner();
    assert!(file.name.ends_with(".png"), "{}", file.name);
    assert_eq!(file.mime_type, "image/png");
    assert_eq!(file.url, format!("/api/files/{}", file.name));
    assert_eq!((file.width, file.height), (1, 1));
    assert_eq!(file.size, PNG.len() as u64);

    let page = client
        .list_files(authed(
            pb::ListFilesRequest {
                page: 1,
                per_page: 60,
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(page.total_items, 1);
    assert_eq!(page.items[0].name, file.name);

    // The bytes come back by name, and by the whole path a record stores.
    for name in [file.name.clone(), file.url.clone()] {
        let reply = client
            .read_file(authed(
                pb::ReadFileRequest {
                    name,
                    size: String::new(),
                },
                &bearer,
            ))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(reply.mime_type, "image/png");
        assert_eq!(reply.data, PNG);
    }

    // A `WxH` copy is built once and served as WebP.
    let thumb = client
        .read_file(authed(
            pb::ReadFileRequest {
                name: file.name.clone(),
                size: "200x200".into(),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(thumb.mime_type, "image/webp");
    assert!(!thumb.data.is_empty());

    // A file over the 4 MiB gRPC default still travels in one message.
    let big = vec![0x5a_u8; 5 * 1024 * 1024];
    let large = client
        .upload_file(authed(
            pb::UploadFileRequest {
                filename: "big.bin".into(),
                mime_type: "application/octet-stream".into(),
                data: big.clone(),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(large.size, big.len() as u64);
    let back = client
        .read_file(authed(
            pb::ReadFileRequest {
                name: large.name.clone(),
                size: String::new(),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(back.data.len(), big.len());

    // A missing name is a clean NotFound, as the scheme handler needs.
    let missing = client
        .read_file(authed(
            pb::ReadFileRequest {
                name: "nope.png".into(),
                size: String::new(),
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(missing.code(), tonic::Code::NotFound);

    // A delete removes the row and the bytes; a second one is NotFound.
    let gone = client
        .delete_file(authed(
            pb::DeleteFileRequest {
                name: large.name.clone(),
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert!(gone.deleted);
    let again = client
        .delete_file(authed(pb::DeleteFileRequest { name: large.name }, &bearer))
        .await
        .unwrap_err();
    assert_eq!(again.code(), tonic::Code::NotFound);

    // Sign-in providers: the secret goes in and comes back as a flag.
    let saved = client
        .set_oauth2(authed(
            pb::SetOauth2Request {
                providers: vec![pb::Oauth2Provider {
                    name: "google".into(),
                    client_id: "client-abc".into(),
                    client_secret: "shh".into(),
                    has_client_secret: false,
                    issuer: String::new(),
                    scope: String::new(),
                }],
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(saved.providers.len(), 1);
    assert!(saved.providers[0].has_client_secret);
    assert_eq!(saved.providers[0].client_secret, "");
    let kept = client
        .get_oauth2(authed(pb::GetOauth2Request {}, &bearer))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(kept.providers[0].client_id, "client-abc");
    // An empty secret keeps the stored one; an empty id turns the provider off.
    let off = client
        .set_oauth2(authed(
            pb::SetOauth2Request {
                providers: vec![pb::Oauth2Provider {
                    name: "google".into(),
                    client_id: String::new(),
                    client_secret: String::new(),
                    has_client_secret: false,
                    issuer: String::new(),
                    scope: String::new(),
                }],
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(off.providers[0].client_id, "");
    assert!(off.providers[0].has_client_secret);
    let unknown = client
        .set_oauth2(authed(
            pb::SetOauth2Request {
                providers: vec![pb::Oauth2Provider {
                    name: "gitlab".into(),
                    client_id: "x".into(),
                    client_secret: String::new(),
                    has_client_secret: false,
                    issuer: String::new(),
                    scope: String::new(),
                }],
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(unknown.code(), tonic::Code::InvalidArgument);
    // The name is a route segment: punctuation a URL cannot carry is refused.
    let misspelled = client
        .set_oauth2(authed(
            pb::SetOauth2Request {
                providers: vec![pb::Oauth2Provider {
                    name: "My SSO".into(),
                    client_id: "x".into(),
                    client_secret: String::new(),
                    has_client_secret: false,
                    issuer: "https://sso.example".into(),
                    scope: String::new(),
                }],
            },
            &bearer,
        ))
        .await
        .unwrap_err();
    assert_eq!(misspelled.code(), tonic::Code::InvalidArgument);

    // Any name works once it names an issuer; the list sent replaces the stored one.
    let apple = client
        .set_oauth2(authed(
            pb::SetOauth2Request {
                providers: vec![
                    pb::Oauth2Provider {
                        name: "google".into(),
                        client_id: "client-abc".into(),
                        client_secret: String::new(),
                        has_client_secret: false,
                        issuer: String::new(),
                        scope: String::new(),
                    },
                    pb::Oauth2Provider {
                        name: "apple".into(),
                        client_id: "com.example.app".into(),
                        client_secret: "jwt".into(),
                        has_client_secret: false,
                        issuer: "https://appleid.apple.com".into(),
                        scope: "name email".into(),
                    },
                ],
            },
            &bearer,
        ))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(apple.providers.len(), 2);
    let apple = apple.providers.iter().find(|p| p.name == "apple").unwrap();
    assert_eq!(apple.issuer, "https://appleid.apple.com");
    assert_eq!(apple.scope, "name email");
    assert!(apple.has_client_secret);
    // The google row was re-sent with a blank secret, so the stored one survives.
    let google = client
        .get_oauth2(authed(pb::GetOauth2Request {}, &bearer))
        .await
        .unwrap()
        .into_inner()
        .providers
        .into_iter()
        .find(|p| p.name == "google")
        .unwrap();
    assert!(google.has_client_secret);

    // The system tables: names, columns and a count that moves with the writes.
    let tables = client
        .list_system_tables(authed(pb::ListSystemTablesRequest {}, &bearer))
        .await
        .unwrap()
        .into_inner();
    let names: Vec<&str> = tables.tables.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"_settings"), "{names:?}");
    assert!(names.contains(&"_migrations"), "{names:?}");
    let settings = tables
        .tables
        .iter()
        .find(|t| t.name == "_settings")
        .unwrap();
    assert!(settings.rows >= 1);
    assert!(settings.columns.iter().any(|c| c.name == "key"));

    let _ = std::fs::remove_dir_all(&dir);
}
