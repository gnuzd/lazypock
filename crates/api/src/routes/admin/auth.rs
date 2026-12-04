use crate::{
    error::{ApiResult, ok},
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/admin/auth/enroll", post(enroll))
        .route("/admin/auth/nonce", post(nonce))
        .route("/admin/auth/token", post(session))
}

#[derive(Deserialize)]
struct Enroll {
    setup_token: String,
    public_key: String,
    device_name: String,
}

async fn enroll(State(state): State<AppState>, Json(body): Json<Enroll>) -> ApiResult<Json<Value>> {
    let device = state
        .auth
        .enroll(&body.setup_token, &body.public_key, &body.device_name)?;
    Ok(ok(json!({ "device_id": device.id, "device_name": device.name })))
}

#[derive(Deserialize)]
struct NonceRequest {
    device_id: String,
}

async fn nonce(State(state): State<AppState>, Json(body): Json<NonceRequest>) -> ApiResult<Json<Value>> {
    let (nonce, expires_at) = state.auth.issue_nonce(&body.device_id)?;
    Ok(ok(json!({ "nonce": nonce, "expires_at": expires_at })))
}

#[derive(Deserialize)]
struct SessionRequest {
    device_id: String,
    nonce: String,
    url: String,
    timestamp: u64,
    signature: String,
}

async fn session(State(state): State<AppState>, Json(body): Json<SessionRequest>) -> ApiResult<Json<Value>> {
    let (token, expires_at) = state.auth.issue_session(
        &body.device_id,
        &body.nonce,
        &body.url,
        body.timestamp,
        &body.signature,
    )?;
    Ok(ok(json!({ "token": token, "expires_at": expires_at })))
}
