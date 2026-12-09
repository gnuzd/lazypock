//! `/api/files`: upload a file, list the library, serve a file or a variant.
//!
//! A record field holds the file *name*; the URL is `/api/files/{name}` for a library
//! upload, or `/api/files/{collection}/{record}/{field}/{name}` for one attached to a
//! record, plus an optional `/400x400` for a fitted WebP copy. Presets are just that
//! shape, so a client never needs a second vocabulary.
//!
//! Who may read what: an attached file is as public as the record naming it (the same
//! `viewRule` a GET of that record runs), and a library upload follows the `files.rules`
//! setting. Writing — upload and delete of library files — follows `files.write`. The
//! short `/api/files/{name}` path never serves an attached file, or it would walk
//! around every collection rule.

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiResult, ok};
use crate::files::{self as stored, Upload};
use crate::state::AppState;
use lazypock_core::Error;
use lazypock_db::files::{self, FileRow};
use lazypock_db::rls::RequestContext;
use lazypock_db::settings;

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/files", post(upload).get(list))
        .route("/api/files/{name}", get(serve_named).delete(destroy_named))
        .route("/api/files/{name}/{size}", get(variant_named))
        .route(
            "/api/files/{collection}/{record}/{field}/{name}",
            get(serve),
        )
        .route(
            "/api/files/{collection}/{record}/{field}/{name}/{size}",
            get(variant),
        )
        .layer(DefaultBodyLimit::max(stored::MAX_UPLOAD))
}

/// The library page: newest uploads first.
#[derive(Deserialize)]
struct ListQuery {
    page: Option<u32>,
    per_page: Option<u32>,
}

struct Uploaded {
    bytes: Vec<u8>,
    filename: String,
    mime_type: String,
}

async fn upload(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> ApiResult<axum::Json<serde_json::Value>> {
    let mut file = None;
    let mut collection = String::new();
    let mut record = String::new();
    let mut field = String::new();

    while let Some(part) = multipart
        .next_field()
        .await
        .map_err(|e| Error::BadRequest(format!("the upload is not a valid form: {e}")))?
    {
        let name = part.name().unwrap_or("").to_string();
        match name.as_str() {
            "file" => {
                let filename = part
                    .file_name()
                    .map(str::to_string)
                    .unwrap_or_else(|| "upload".to_string());
                let mime_type = part
                    .content_type()
                    .unwrap_or("application/octet-stream")
                    .to_string();
                let bytes = part
                    .bytes()
                    .await
                    .map_err(|e| Error::BadRequest(format!("the upload was cut short: {e}")))?;
                file = Some(Uploaded {
                    bytes: bytes.to_vec(),
                    filename,
                    mime_type,
                });
            }
            "collection" => collection = text(part).await?,
            "record" => record = text(part).await?,
            "field" => field = text(part).await?,
            _ => {}
        }
    }

    let Some(file) = file else {
        return Err(Error::BadRequest("the form needs a `file` part".into()).into());
    };
    if file.bytes.is_empty() {
        return Err(Error::BadRequest("the uploaded file is empty".into()).into());
    }

    // Either every part of the record path is given, or it is a library upload.
    let attached = [&collection, &record, &field]
        .iter()
        .filter(|p| !p.is_empty())
        .count();
    if attached != 0 && attached != 3 {
        return Err(
            Error::BadRequest("send `collection`, `record` and `field` together".into()).into(),
        );
    }
    if attached == 3 {
        let known = state
            .schemas
            .get(&collection)
            .is_some_and(|c| c.fields.iter().any(|f| f.name.as_str() == field));
        if !known {
            return Err(Error::NotFound(format!("no field {field:?} in {collection:?}")).into());
        }
    } else if !allowed(&state, settings::file_rules(&state.db).await?.write, None).await? {
        return Err(Error::Forbidden("uploading needs the file write rule".into()).into());
    }

    let row = stored::store(
        &state,
        Upload {
            bytes: &file.bytes,
            filename: &file.filename,
            mime_type: &file.mime_type,
            collection: &collection,
            record: &record,
            field: &field,
        },
    )
    .await?;

    let mut item = stored::item(&row);
    item["url"] = serde_json::json!(stored::url(&collection, &record, &field, &row.filename));
    Ok(ok(item))
}

async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(60).clamp(1, 200) as u32;
    if !allowed(&state, settings::file_rules(&state.db).await?.read, None).await? {
        return Err(Error::Forbidden("listing the library needs the file read rule".into()).into());
    }
    let (rows, total) = stored::library(&state, per_page, (page - 1) * per_page).await?;
    let items = rows.iter().map(stored::item).collect::<Vec<_>>();
    Ok(ok(
        json!({ "page": page, "perPage": per_page, "totalItems": total, "items": items }),
    ))
}

/// A library file by name, plus its variants: the shape everything else links to.
async fn serve_named(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    Ok(served(named(&state, &name, None).await?))
}

/// Removes a library file; refused while a record still names it.
async fn destroy_named(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    // No row narrowing here: `write` decides whether this request may touch the
    // library at all, and the delete itself refuses a file a record still names.
    if !allowed(&state, settings::file_rules(&state.db).await?.write, None).await? {
        return Err(Error::Forbidden("deleting needs the file write rule".into()).into());
    }
    stored::delete(&state, &name).await?;
    Ok(ok(serde_json::json!({ "deleted": true })))
}

async fn variant_named(
    State(state): State<AppState>,
    Path((name, size)): Path<(String, String)>,
) -> ApiResult<Response> {
    Ok(served(named(&state, &name, Some(&size)).await?))
}

async fn serve(
    State(state): State<AppState>,
    Path((collection, record, field, name)): Path<(String, String, String, String)>,
) -> ApiResult<Response> {
    let row = found(&state, &collection, &record, &field, &name).await?;
    Ok(served(readable(&state, &row, None).await?))
}

async fn variant(
    State(state): State<AppState>,
    Path((collection, record, field, name, size)): Path<(String, String, String, String, String)>,
) -> ApiResult<Response> {
    let row = found(&state, &collection, &record, &field, &name).await?;
    Ok(served(readable(&state, &row, Some(&size)).await?))
}

/// A library upload by its short path, for a request that may read it. A `404` for a
/// file that does not exist, is attached to a record, or the caller may not see: the
/// three are indistinguishable on purpose.
async fn named(state: &AppState, name: &str, size: Option<&str>) -> Result<Payload, Error> {
    let row = stored::by_name(state, name).await?;
    if !row.record.is_empty() {
        return Err(Error::NotFound(format!("no file {name:?}")).into());
    }
    readable(state, &row, size).await
}

async fn found(
    state: &AppState,
    collection: &str,
    record: &str,
    field: &str,
    name: &str,
) -> Result<FileRow, Error> {
    files::find(&state.db, collection, record, field, name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no file {name:?}")))
}

async fn readable(state: &AppState, row: &FileRow, size: Option<&str>) -> Result<Payload, Error> {
    if !stored::authorize(state, row, &context()).await? {
        return Err(Error::NotFound(format!("no file {:?}", row.filename)).into());
    }
    // A bucket with a public base URL or presigning hands out its own URL, so the
    // bytes never travel through this server.
    if let Some(location) = stored::direct(state, row, size).await {
        return Ok(Payload::Moved(location));
    }
    let (mime_type, bytes) = stored::read(state, row, size).await?;
    Ok(Payload::Bytes(mime_type, bytes))
}

/// Whether `rule` lets this request through for library files; a per-file check names
/// the file so the rule can look at its row.
async fn allowed(
    state: &AppState,
    rule: Option<String>,
    name: Option<&str>,
) -> Result<bool, Error> {
    Ok(files::rule_allows(&state.db, &context(), rule.as_deref(), name).await?)
}

/// Who is asking.
///
/// shortcut: the REST API has no end-user authentication yet, so every request is
/// anonymous and the two `files` rules are the only door; pass the signed-in user's
/// context here once `extract.rs` can build one.
fn context() -> RequestContext {
    RequestContext::anonymous()
}

/// What a read produced: the bytes, or a URL to follow instead.
enum Payload {
    Bytes(String, Vec<u8>),
    Moved(String),
}

/// A read file, ready to send.
fn served(payload: Payload) -> Response {
    match payload {
        Payload::Bytes(mime_type, bytes) => as_file(&mime_type, bytes),
        Payload::Moved(location) => match HeaderValue::from_str(&location) {
            Ok(location) => {
                let mut response = Response::new(Body::empty());
                *response.status_mut() = StatusCode::TEMPORARY_REDIRECT;
                response.headers_mut().insert(header::LOCATION, location);
                response
            }
            Err(_) => {
                tracing::error!(%location, "a storage URL is not a valid header value");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the storage URL is malformed",
                )
                    .into_response()
            }
        },
    }
}

fn as_file(mime_type: &str, bytes: Vec<u8>) -> Response {
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    if let Ok(mime) = HeaderValue::from_str(mime_type) {
        headers.insert(header::CONTENT_TYPE, mime);
    }
    // A name embeds a random id, so the bytes behind it never change.
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    response
}

async fn text(part: axum::extract::multipart::Field<'_>) -> Result<String, Error> {
    part.text()
        .await
        .map_err(|e| Error::BadRequest(format!("the form value was cut short: {e}")))
}
