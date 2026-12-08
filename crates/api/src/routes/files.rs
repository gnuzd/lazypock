//! `/api/files`: upload a file, list the library, serve a file or a variant.
//!
//! A record field holds the file *name*; the URL is `/api/files/{name}`, or the
//! older `/api/files/{collection}/{record}/{field}/{name}` for a file attached to a
//! record, plus an optional `/400x400` for a fitted WebP copy. Presets are just that
//! shape, so a client never needs a second vocabulary.
//!
//! shortcut: no per-user file rules yet; a file is readable by whoever holds its URL,
//! which is unguessable because the name embeds a 15-character id. Apply `files.rules`
//! (the policy table is seeded by `0014_file_rls.sql`) before files hold private data.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;

use crate::error::{ok, ApiResult};
use crate::files::{self as stored, Upload};
use crate::state::AppState;
use lazypock_core::Error;
use lazypock_db::files;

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
    let row = stored::by_name(&state, &name).await?;
    let (mime_type, bytes) = stored::read(&state, &row, None).await?;
    Ok(as_file(&mime_type, bytes))
}

/// Removes a library file; refused while a record still names it.
async fn destroy_named(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    stored::delete(&state, &name).await?;
    Ok(ok(serde_json::json!({ "deleted": true })))
}

async fn variant_named(
    State(state): State<AppState>,
    Path((name, size)): Path<(String, String)>,
) -> ApiResult<Response> {
    let row = stored::by_name(&state, &name).await?;
    let (mime_type, bytes) = stored::read(&state, &row, Some(&size)).await?;
    Ok(as_file(&mime_type, bytes))
}

async fn serve(
    State(state): State<AppState>,
    Path((collection, record, field, name)): Path<(String, String, String, String)>,
) -> ApiResult<Response> {
    let row = files::find(&state.db, &collection, &record, &field, &name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no file {name:?}")))?;
    let (mime_type, bytes) = stored::read(&state, &row, None).await?;
    Ok(as_file(&mime_type, bytes))
}

async fn variant(
    State(state): State<AppState>,
    Path((collection, record, field, name, size)): Path<(String, String, String, String, String)>,
) -> ApiResult<Response> {
    let row = files::find(&state.db, &collection, &record, &field, &name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no file {name:?}")))?;
    let (mime_type, bytes) = stored::read(&state, &row, Some(&size)).await?;
    Ok(as_file(&mime_type, bytes))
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
