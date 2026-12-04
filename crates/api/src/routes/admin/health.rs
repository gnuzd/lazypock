use crate::state::AppState;
use axum::{Json, Router, extract::State, routing::get};
use serde_json::{Value, json};

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/admin/health", get(health))
}

/// Whether the server is set up, and what it is running.
async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "code": 200,
        "message": "OK",
        "data": {
            "version": env!("CARGO_PKG_VERSION"),
            "configured": state.auth.device_count() > 0,
        },
    }))
}
