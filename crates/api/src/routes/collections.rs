//! `GET /api/collections`: the schema, for the SDK generator.
//!
//! A collection's definition carries its access rules, so this is not public. The
//! caller must be the enrolled studio device or a valid API key ([`SchemaReader`]);
//! an API key reads the schema and nothing else.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::Value;

use crate::error::ApiResult;
use crate::extract::SchemaReader;
use crate::state::AppState;
use lazypock_db::Collection;

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/collections", get(list))
}

async fn list(
    State(state): State<AppState>,
    _reader: SchemaReader,
) -> ApiResult<Json<Vec<Value>>> {
    let mut items: Vec<Collection> = state
        .schemas
        .cache()
        .snapshot()
        .iter()
        .map(|collection| collection.as_ref().clone())
        .collect();
    items.sort_by_key(|a| a.name.to_string());
    Ok(Json(items.iter().map(Collection::to_admin_json).collect()))
}