//! `/api/collections/{collection}/records`: the records API end users call.
//!
//! The routes are a fixed shape and the collection is a path segment, so a
//! collection created a second ago is served without a restart; an unknown name
//! is a 404 from [`schema`].
//!
//! Who is asking is the whole point. This surface never accepts the enrolled
//! device key — the studio reaches the server over gRPC with that key — so every
//! call here is an end-user call: [`Caller`] turns a session token into an identity
//! and the collection rules decide what it may see and write — `""` means everyone,
//! an absent rule means nobody. A request with no session is anonymous, so the same
//! rules that serve a visitor serve a signed-in user, only with `@request.auth.*`
//! filled in.
//!
//! Signing up is a `create` with a `password`: [`prepare`] hashes it into the
//! credential column the client may not set itself.
//!
//! Every write passes the deployed event hooks first (`crate::hooks`), and the hook
//! runs *after* `prepare`: it sees the record as it would be written, never the
//! password that went with it.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::get;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::password;
use crate::error::{ApiResult, ok, too_many_requests};
use crate::extract::Caller;
use crate::state::AppState;
use lazypock_core::Error;
use lazypock_db::records::{self, Expand, ListParams};
use lazypock_db::{Collection, Field, FieldType, auth as db_auth, is_multiple};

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
    /// Relations to fill in: `*` or a comma-separated list of relation fields.
    expand: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpandQuery {
    expand: Option<String>,
}

/// The relations `expand` names, resolved to the collections their ids point at:
/// `*` is every relation field, otherwise a comma-separated list of paths. A name
/// that is not a relation is a 400, the same as an unknown `fields` column.
///
/// A dotted path nests (`post.author`) or projects (`user.email`: only `id` and
/// `email` of the expanded record). Expansion reads the target records inside the
/// caller's transaction, so their rules decide what comes back; an id the caller may
/// not read expands to `null`.
fn expand_targets(
    state: &AppState,
    c: &Collection,
    spec: Option<&str>,
) -> Result<Vec<Expand>, Error> {
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Vec::new());
    };
    if spec == "*" {
        let mut out = Vec::new();
        for field in c.fields.iter().filter(|f| f.ty == FieldType::Relation) {
            out.push(expand_of(state, field)?);
        }
        return Ok(out);
    }
    let mut out: Vec<Expand> = Vec::new();
    for path in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        add_expand(state, c, &mut out, path)?;
    }
    Ok(out)
}

/// The `Expand` of one relation field, not yet nested or projected.
fn expand_of(state: &AppState, field: &Field) -> Result<Expand, Error> {
    let target = field
        .options
        .get("collectionName")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            Error::BadRequest(format!("expand: {} has no target collection", field.name))
        })?;
    let collection = state.schemas.get(target).ok_or_else(|| {
        Error::BadRequest(format!("expand: collection {target:?} does not exist"))
    })?;
    Ok(Expand {
        field: field.name.to_string(),
        multiple: is_multiple(&field.options),
        target: collection,
        fields: None,
        children: Vec::new(),
    })
}

/// Add `path` (`post`, `post.author`, `user.email`) to the tree, merging with a node
/// already there.
fn add_expand(
    state: &AppState,
    c: &Collection,
    nodes: &mut Vec<Expand>,
    path: &str,
) -> Result<(), Error> {
    let (head, rest) = match path.split_once('.') {
        Some((head, rest)) => (head, Some(rest)),
        None => (path, None),
    };
    let slot = nodes.iter().position(|n| n.field == head);
    let idx = match slot {
        Some(i) => {
            let node = &nodes[i];
            // A bare name means every visible column; a sub-path narrows or nests.
            let bare = node.fields.is_none() && node.children.is_empty();
            let conflict = if rest.is_none() { !bare } else { bare };
            if conflict {
                return Err(Error::BadRequest(format!(
                    "expand: {head:?} is given both bare and with a sub-path"
                )));
            }
            if rest.is_none() {
                return Ok(());
            }
            i
        }
        None => {
            let field = c
                .fields
                .iter()
                .find(|f| f.name.as_str() == head && !f.hidden() && f.ty == FieldType::Relation)
                .ok_or_else(|| {
                    Error::BadRequest(format!("expand: {head:?} is not a relation field"))
                })?;
            nodes.push(expand_of(state, field)?);
            nodes.len() - 1
        }
    };
    let Some(rest) = rest else { return Ok(()) };
    let node = &mut nodes[idx];
    let target = node.target.clone();
    let (next, _) = match rest.split_once('.') {
        Some((next, _)) => (next, ()),
        None => (rest, ()),
    };
    let nested = target
        .fields
        .iter()
        .any(|f| f.name.as_str() == next && !f.hidden() && f.ty == FieldType::Relation);
    if nested {
        return add_expand(state, &target, &mut node.children, rest);
    }
    if rest.contains('.') {
        return Err(Error::BadRequest(format!(
            "expand: {next:?} is not a relation of collection {:?}",
            target.name.as_str()
        )));
    }
    if !target.visible_columns().contains(&rest) {
        return Err(Error::BadRequest(format!("expand: unknown field {rest:?}")));
    }
    match &mut node.fields {
        Some(fields) => {
            fields.push(',');
            fields.push_str(rest);
        }
        None => node.fields = Some(rest.to_string()),
    }
    Ok(())
}

async fn list(
    State(state): State<AppState>,
    Path(collection): Path<String>,
    Query(query): Query<ListQuery>,
    caller: Caller,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let snapshot = state.schemas.cache().snapshot();
    let expand = expand_targets(&state, &schema, query.expand.as_deref())?;
    let page = records::list_as(
        &state.db,
        &schema,
        &caller.context(),
        &ListParams {
            schema: Some(&snapshot),
            filter: query.filter.as_deref(),
            sort: query.sort.as_deref(),
            fields: query.fields.as_deref(),
            expand: &expand,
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
    Query(query): Query<ExpandQuery>,
    caller: Caller,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let expand = expand_targets(&state, &schema, query.expand.as_deref())?;
    // A row the view rule hides is not there at all, the same answer as a bad id.
    records::view_as(&state.db, &schema, &caller.context(), &id, &expand)
        .await?
        .map(ok)
        .ok_or_else(|| Error::NotFound(format!("record {id:?} does not exist")).into())
}

async fn create(
    State(state): State<AppState>,
    Path(collection): Path<String>,
    caller: Caller,
    headers: axum::http::HeaderMap,
    body: axum::Json<Value>,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let connection_id = crate::extract::connection_id(&headers).unwrap_or_default();
    let mut body = body.0;

    // Sign-up: the password becomes a credential column, which only the server writes.
    let hash = password::prepare(&schema, &mut body).await?;
    // A create that carries a password is a sign-up; the collection can close that.
    if hash.is_some() && !schema.allow_signup() {
        return Err(Error::Forbidden("sign-up is disabled for this collection".into()).into());
    }
    if hash.is_some() {
        // shortcut: checked, then written. Two simultaneous sign-ups for one address
        // can both pass; a unique index on the auth table is the real fix.
        let email = body.get("email").and_then(Value::as_str).unwrap_or("");
        if !email.is_empty() {
            let conn = state.db.conn().await?;
            let taken = db_auth::find_by_email(&**conn, &schema, email)
                .await?
                .is_some();
            if taken {
                return Err(Error::BadRequest("that email is already registered".into()).into());
            }
        }
    }
    let extra = extra(hash.as_deref());
    let ctx = caller.context_with_connection_id(&connection_id);
    state.hooks.before_create(&schema, &ctx, &mut body).await?;
    state
        .plugins
        .before_record("record.create", &schema, &ctx, &mut body)
        .await?;
    let record = records::create_as(&state.db, &schema, &ctx, &body, &extra).await?;
    Ok(ok(record))
}

/// The credential columns the API prepared for this write.
fn extra(hash: Option<&str>) -> Vec<records::Extra<'_>> {
    hash.map(|h| ("password_hash", h)).into_iter().collect()
}

async fn update(
    State(state): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
    caller: Caller,
    headers: axum::http::HeaderMap,
    body: axum::Json<Value>,
) -> ApiResult<axum::response::Response> {
    let schema = schema(&state, &collection)?;
    let connection_id = crate::extract::connection_id(&headers).unwrap_or_default();
    let mut body = body.0;
    // A password change is an account takeover if the session that asks for it was
    // stolen, so the account's own password is the price. A rule that lets somebody
    // else edit the record (the studio, an account without the old password) pays
    // nothing extra but ends every session the record had.
    let own = caller
        .user()
        .is_some_and(|user| user.collection.id == schema.id && user.id == id);
    let changes_password = schema.ty.is_auth()
        && body
            .get("password")
            .and_then(Value::as_str)
            .is_some_and(|password| !password.is_empty());
    if changes_password && own {
        let old = body
            .get("oldPassword")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        // The same budget sign-in has, so a stolen session cannot guess its way in.
        let ip = crate::auth::session::client_ip(&headers);
        if let Err(retry) = state.limits.check(&format!("change:{id}"), ip.as_deref()) {
            return Ok(too_many_requests(
                retry,
                "too many attempts; try again later",
            ));
        }
        if old.is_empty() {
            return Err(Error::BadRequest("the current password is required".into()).into());
        }
        // An account with no password of its own (it only ever used a provider) has
        // nothing to prove.
        let stored = db_auth::password_hash(&state.db, &schema, &id).await?;
        if let Some(stored) = stored.filter(|hash| !hash.is_empty())
            && !password::verify(old, stored).await
        {
            return Err(Error::Unauthorized("invalid email or password".into()).into());
        }
    }
    if schema.ty.is_auth() {
        // A credential, and not a column: the write below would be refused with it.
        if let Some(map) = body.as_object_mut() {
            map.remove("oldPassword");
        }
    }
    let hash = password::prepare(&schema, &mut body).await?;
    let extra = extra(hash.as_deref());
    let ctx = caller.context_with_connection_id(&connection_id);
    state.hooks.before_update(&schema, &ctx, &mut body).await?;
    state
        .plugins
        .before_record("record.update", &schema, &ctx, &mut body)
        .await?;
    let Some(record) = records::update_as(&state.db, &schema, &ctx, &id, &body, &extra).await?
    else {
        return Err(Error::NotFound(format!("record {id:?} does not exist")).into());
    };
    if hash.is_some() && schema.ty.is_auth() {
        let conn = state.db.conn().await?;
        match caller.user() {
            // The one that just changed the password stays signed in.
            Some(user) if own => {
                db_auth::revoke_record_sessions_except(&**conn, &schema.id, &id, &user.token_hash)
                    .await?
            }
            _ => db_auth::revoke_record_sessions(&**conn, &schema.id, &id).await?,
        }
    }
    Ok(ok(record).into_response())
}

async fn remove(
    State(state): State<AppState>,
    Path((collection, id)): Path<(String, String)>,
    caller: Caller,
    headers: axum::http::HeaderMap,
) -> ApiResult<axum::Json<Value>> {
    let schema = schema(&state, &collection)?;
    let connection_id = crate::extract::connection_id(&headers).unwrap_or_default();
    let ctx = caller.context_with_connection_id(&connection_id);
    state.hooks.before_delete(&schema, &ctx, &id).await?;
    let mut deleted = json!({ "id": id });
    state
        .plugins
        .before_record("record.delete", &schema, &ctx, &mut deleted)
        .await?;
    if !records::delete_as(&state.db, &schema, &ctx, &id).await? {
        return Err(Error::NotFound(format!("record {id:?} does not exist")).into());
    }
    if schema.ty.is_auth() {
        // The account is gone, so its sessions have nothing to name any more.
        let conn = state.db.conn().await?;
        db_auth::revoke_record_sessions(&**conn, &schema.id, &id).await?;
    }
    Ok(ok(json!({ "deleted": true })))
}
