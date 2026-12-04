use crate::{
    error::{ApiResult, ok},
    routes::admin::bearer,
    state::AppState,
};
use axum::{
    Json, Router,
    extract::State,
    http::HeaderMap,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/admin/devices/invite", post(invite))
}

#[derive(Deserialize)]
struct InviteRequest {
    device_name: String,
}

/// Mints a one-time setup token for another device. `device_name` is recorded
/// only in the response, so the caller can label what the token is for.
async fn invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<InviteRequest>,
) -> ApiResult<Json<Value>> {
    let token = bearer(&headers)?;
    let device_id = state.auth.verify_session(&token)?;
    let setup_token = state.auth.mint_setup_token()?;
    Ok(ok(json!({ "setup_token": setup_token, "device_name": body.device_name, "created_by": device_id })))
}
