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
use serde_json::{Value, json};
use tower::ServiceExt;

fn app_and_token() -> (Router, String, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("lazypock-http-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let config = Config {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        state_file: path.clone(),
        log_level: LogLevel::Info,
        log_format: LogFormat::Text,
    };
    let auth = Auth::load(config.state_file.clone()).unwrap();
    let token = auth.setup_token().expect("a bootstrap token");
    (router().with_state(AppState::new(config, auth)), token, path)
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
    let (app, setup_token, state_file) = app_and_token();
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
