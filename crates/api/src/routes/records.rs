//! `/api/collections/{collection}/records`: the records API end users call.
//!
//! The routes are a fixed shape and the collection is a path segment, so a
//! collection created a second ago is served without a restart; an unknown name
//! is a 404 from [`schema`].
//!
//! Who is asking is the whole point. This surface never accepts the enrolled
//! device key — the studio reaches the server over gRPC with that key — so every
//! call here is an end-user call, and the collection rules decide what it may
//! see and write: `""` means everyone, an absent rule means nobody. That is why
//! the handlers pass an anonymous [`RequestContext`] and never the owner one.
//!
//! shortcut: anonymous is the only caller until auth collections can sign in; the
//! extractor for them belongs in `extract.rs` next to [`crate::extract::Superuser`],
//! and then [`context`] learns the authenticated branch.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::{get, patch};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiResult, ok};
use crate::state::AppState;
use lazypock_core::Error;
use lazypock_db::records::{self, ListParams};
use lazypock_db::{Collection, RequestContext};

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/collections/{collection}/records",
        get(list).post(create),
    )
    .route(
        "/api/collections/{collection}/records/{id}",
        get(find).patch(update).delete(remove),
    )
}

/// The caller of a records request: an end user, never the device.
///
/// One place to change when auth collections can sign in and the context carries
/// `@request.auth.*`; until then every caller is anonymous and the rules speak.
fn context() -> RequestContext {
    RequestContext::anonymous()
}

/// The collection behind a path segment. Everything else in the module starts
/// here, so one lookup rule covers every verb.
fn schema(state: &AppState, name: &str) -> Result<Arc<Collection>, Error> {
    state
        .schemas
        .get(name)
        .ok_or_else(|| Error::NotFound(format!("collection {name:?} does not exist")))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListQuery {
    filter: Option<String>,
    sort: Option<String>,
    /// Comma-separated columns; `id` is always returned.
    fields: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

async fn list(
    State(state): State<AppState>,
    Path(collection): Path<String>,
    Query(query): Query<ListQuery>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let page = records::list_as(
        &state.db,
        &schema,
        &context(),
        &ListParams {
            filter: query.filter.as_deref(),
            sort: query.sort.as_deref(),
            fields: query.fields.as_deref(),
            page: query.page.unwrap_or(1),
            per_page: query.per_page.unwrap_or(30),
        },
    )
    .await?;

    Ok(ok(json!({
        "page": page.page,
        "perPage": page.per_page,
        "totalItems": page.total_items,
        "items": page.items,
    })))
}

async fn find(
    State(state): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    // A row the view rule hides is not there at all, the same answer as a bad id.
    records::view_as(&state.db, &schema, &context(), &id)
        .await?
        .map(ok)
        .ok_or_else(|| Error::NotFound(format!("record {id:?} does not exist")).into())
}

async fn create(
    State(state): State<AppState>,
    Path(collection): Path<String>,
    body: axum::Json<Value>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let record = records::create_as(&state.db, &schema, &context(), &body, &[]).await?;
    Ok(ok(record))
}

async fn update(
    State(state): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
    body: axum::Json<Value>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let record = records::update_as(&state.db, &schema, &context(), &id, &body, &[]).await?;
    record
        .map(ok)
        .ok_or_else(|| Error::NotFound(format!("record {id:?} does not exist")).into())
}

async fn remove(
    State(state): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    if !records::delete_as(&state.db, &schema, &context(), &id).await? {
        return Err(Error::NotFound(format!("record {id:?} does not exist")).into());
    }
    Ok(ok(json!({ "deleted": true })))
}
