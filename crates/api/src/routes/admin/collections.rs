//! Managing collections, fields and rules. **Superuser only.**
//!
//! Every change goes through `state.schemas` (`SchemaStore`), which reloads this node's
//! cache right after the write: the next request already sees the new collection.
//! Other nodes follow through NOTIFY.
//!
//! These responses are for the Studio, so `fields` is the whole table: the built-in `id`,
//! `created`, `updated`, the auth collection's own fields and **hidden fields too**, each
//! with computed `system` and `hidden` flags. The records API never returns those hidden
//! fields or any credential; a collection you fetched here can be posted back as-is
//! (output-only parts are ignored on input).

use crate::error::{ApiError, ApiResult};
use crate::extract::Superuser;
use crate::state::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use lazypock_core::Error;
use lazypock_db::{
    Collection, Field, Ident, Rules, normalize_collection_input, normalize_field_input,
};
use serde_json::{Value, json};

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/collections", get(list).post(create))
        .route(
            "/api/collections/{name}",
            get(show).patch(update).delete(remove),
        )
        .route("/api/collections/{name}/fields", post(add_field))
        .route(
            "/api/collections/{name}/fields/{field}",
            delete(drop_field).patch(rename_field),
        )
}

fn ident(s: &str) -> ApiResult<Ident> {
    Ok(Ident::new(s)?)
}

fn parse<T: serde::de::DeserializeOwned>(v: Value, what: &str) -> ApiResult<T> {
    // serde's message names the offending field; it is ours, not a driver's.
    serde_json::from_value(v)
        .map_err(|e| ApiError(Error::Validation(format!("invalid {what}: {e}"))))
}

fn body(b: Result<Json<Value>, JsonRejection>) -> ApiResult<Value> {
    Ok(b?.0)
}

fn current(state: &AppState, name: &str) -> ApiResult<Json<Value>> {
    let c = state
        .schemas
        .get(name)
        .ok_or_else(|| ApiError(Error::NotFound(format!("collection {name}"))))?;
    Ok(Json(c.to_admin_json()))
}

async fn list(_: Superuser, State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let snapshot = state.schemas.cache().snapshot();
    let mut sorted: Vec<&Collection> = snapshot.iter().map(|c| &**c).collect();
    sorted.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
    let items: Vec<Value> = sorted.iter().map(|c| c.to_admin_json()).collect();
    let total = items.len();
    Ok(Json(
        json!({ "page": 1, "perPage": total, "totalItems": total, "items": items }),
    ))
}

async fn show(
    _: Superuser,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Json<Value>> {
    current(&state, &name)
}

async fn create(
    _: Superuser,
    State(state): State<AppState>,
    b: Result<Json<Value>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let mut body = body(b)?;
    normalize_collection_input(&mut body)?;
    let collection: Collection = parse(body, "collection")?;
    let stored = state.schemas.create(&collection).await?;
    Ok((StatusCode::CREATED, Json(stored.to_admin_json())))
}

/// `{ "name": "...", "rules": { "listRule": ..., ... } }`, either or both.
async fn update(
    _: Superuser,
    State(state): State<AppState>,
    Path(name): Path<String>,
    b: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = body(b)?;
    let (new_name, rules) = (body.get("name"), body.get("rules"));
    if new_name.is_none() && rules.is_none() {
        return Err(ApiError(Error::BadRequest(
            "send `name` and/or `rules`".into(),
        )));
    }
    let from = ident(&name)?;
    if let Some(rules) = rules {
        let rules: Rules = parse(rules.clone(), "rules")?;
        state.schemas.set_rules(&from, &rules).await?;
    }
    let mut now = name;
    if let Some(n) = new_name {
        let to = ident(
            n.as_str()
                .ok_or_else(|| ApiError(Error::Validation("name must be a string".into())))?,
        )?;
        state.schemas.rename(&from, &to).await?;
        now = to.to_string();
    }
    current(&state, &now)
}

async fn remove(
    _: Superuser,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    state.schemas.delete(&ident(&name)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_field(
    _: Superuser,
    State(state): State<AppState>,
    Path(name): Path<String>,
    b: Result<Json<Value>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let mut body = body(b)?;
    if body.get("system").and_then(Value::as_bool) == Some(true) {
        return Err(ApiError(Error::Validation(
            "system fields are provided by the engine and cannot be added".into(),
        )));
    }
    normalize_field_input(&mut body)?;
    let field: Field = parse(body, "field")?;
    let stored = state.schemas.add_field(&ident(&name)?, &field).await?;
    Ok((StatusCode::CREATED, Json(stored.to_admin_json(false))))
}

async fn drop_field(
    _: Superuser,
    State(state): State<AppState>,
    Path((name, field)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    state
        .schemas
        .drop_field(&ident(&name)?, &ident(&field)?)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `{ "name": "newName" }`
async fn rename_field(
    _: Superuser,
    State(state): State<AppState>,
    Path((name, field)): Path<(String, String)>,
    b: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let body = body(b)?;
    let to = ident(
        body.get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| ApiError(Error::Validation("name is required".into())))?,
    )?;
    state
        .schemas
        .rename_field(&ident(&name)?, &ident(&field)?, &to)
        .await?;
    current(&state, &name)
}
