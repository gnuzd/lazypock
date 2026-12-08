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

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiResult, ok};
use crate::state::AppState;
use lazypock_core::Error;
use lazypock_db::files::{self, NewFile};

/// A single upload may be large; the default axum limit is 2 MiB.
const MAX_UPLOAD: usize = 32 * 1024 * 1024;

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/files", post(upload).get(list))
        .route("/api/files/{name}", get(serve_named))
        .route("/api/files/{name}/{size}", get(variant_named))
        .route(
            "/api/files/{collection}/{record}/{field}/{name}",
            get(serve),
        )
        .route(
            "/api/files/{collection}/{record}/{field}/{name}/{size}",
            get(variant),
        )
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
}

/// The library page: newest uploads first.
#[derive(Deserialize)]
struct ListQuery {
    page: Option<u32>,
    per_page: Option<u32>,
}

struct Upload {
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
                file = Some(Upload {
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
    let attached = [&collection, &record, &field].iter().filter(|p| !p.is_empty()).count();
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

    let id = files::next_id();
    let extension = extension_of(&file.filename);
    let stored = if extension.is_empty() {
        id.clone()
    } else {
        format!("{id}.{extension}")
    };
    let dir = if collection.is_empty() {
        "_library"
    } else {
        &collection
    };
    let key = format!("{dir}/{stored}");
    let size = file.bytes.len() as i64;
    let (width, height) = lazypock_files::probe(&file.bytes)
        .map(|(w, h)| (Some(w as i32), Some(h as i32)))
        .unwrap_or((None, None));

    let row = files::insert(
        &state.db,
        &NewFile {
            filename: &stored,
            extension: &extension,
            mime_type: &file.mime_type,
            size,
            storage_path: &key,
            collection_name: &collection,
            record_id: &record,
            field_name: &field,
            origin: if collection.is_empty() { "library" } else { "field" },
            width,
            height,
            uploaded_by: "",
        },
        &id,
    )
    .await?;

    if let Err(e) = state.files.save(&key, &file.bytes).await {
        // The row must not outlive its bytes: queue it for the reaper instead.
        let _ = files::remove(&state.db, &id).await;
        return Err(e.into());
    }

    Ok(ok(json!({
        "id": row.id,
        "name": row.filename,
        "mime": row.mime_type,
        "size": row.size,
        "width": row.width,
        "height": row.height,
        "url": url(&collection, &record, &field, &row.filename),
    })))
}

async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> ApiResult<axum::Json<serde_json::Value>> {
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(60).clamp(1, 200) as u32;
    let (rows, total) = files::library(&state.db, per_page, (page - 1) * per_page).await?;
    let items = rows.iter().map(|row| describe(row)).collect::<Vec<_>>();
    Ok(ok(
        json!({ "page": page, "perPage": per_page, "totalItems": total, "items": items }),
    ))
}

/// What a client needs to show an upload, and the URL it can hand to a record.
fn describe(row: &lazypock_db::files::FileRow) -> serde_json::Value {
    json!({
        "id": row.id,
        "name": row.filename,
        "mime": row.mime_type,
        "size": row.size,
        "width": row.width,
        "height": row.height,
        "url": url("", "", "", &row.filename),
    })
}

/// A library file by name, plus its variants: the shape everything else links to.
async fn serve_named(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    let row = files::by_name(&state.db, &name).await?;
    let Some(row) = row else {
        return Err(Error::NotFound(format!("no file {name:?}")).into());
    };
    let bytes = state.files.read(&row.storage_path).await?;
    Ok(as_file(&row.mime_type, bytes))
}

async fn variant_named(
    State(state): State<AppState>,
    Path((name, size)): Path<(String, String)>,
) -> ApiResult<Response> {
    let row = files::by_name(&state.db, &name).await?;
    let Some(row) = row else {
        return Err(Error::NotFound(format!("no file {name:?}")).into());
    };
    resized(&state, &row, &size).await
}

async fn serve(
    State(state): State<AppState>,
    Path((collection, record, field, name)): Path<(String, String, String, String)>,
) -> ApiResult<Response> {
    let row = files::find(&state.db, &collection, &record, &field, &name).await?;
    let Some(row) = row else {
        return Err(Error::NotFound(format!("no file {name:?}")).into());
    };
    let bytes = state.files.read(&row.storage_path).await?;
    Ok(as_file(&row.mime_type, bytes))
}

async fn variant(
    State(state): State<AppState>,
    Path((collection, record, field, name, size)): Path<(String, String, String, String, String)>,
) -> ApiResult<Response> {
    let row = files::find(&state.db, &collection, &record, &field, &name).await?;
    let Some(row) = row else {
        return Err(Error::NotFound(format!("no file {name:?}")).into());
    };
    resized(&state, &row, &size).await
}

/// `WxH`, cached under the row's `variants` once it has been built.
async fn resized(
    state: &AppState,
    row: &lazypock_db::files::FileRow,
    size: &str,
) -> ApiResult<Response> {
    let (width, height) = parse_size(size)?;

    if let Some(key) = row.variants.get(size).and_then(|v| v.as_str()) {
        if let Ok(bytes) = state.files.read(key).await {
            return Ok(as_file("image/webp", bytes));
        }
    }

    let source = state.files.read(&row.storage_path).await?;
    let bytes = lazypock_files::variant(source, width, height).await?;
    let key = lazypock_files::variant_key(&row.storage_path, size);
    state.files.save(&key, &bytes).await?;
    files::set_variant(&state.db, &row.id, size, &key).await?;
    Ok(as_file("image/webp", bytes))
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

/// The URL a record field holds; a library file is the short shape.
pub fn url(collection: &str, record: &str, field: &str, name: &str) -> String {
    if collection.is_empty() {
        return format!("/api/files/{name}");
    }
    format!("/api/files/{collection}/{record}/{field}/{name}")
}

/// `400x400` → `(400, 400)`; capped so one request cannot ask for a gigapixel copy.
fn parse_size(size: &str) -> Result<(u32, u32), Error> {
    let invalid = || Error::BadRequest(format!("{size:?} is not a WxH image size"));
    let (w, h) = size.split_once('x').ok_or_else(invalid)?;
    let parse = |s: &str| s.parse::<u32>().map_err(|_| invalid());
    let (w, h) = (parse(w)?, parse(h)?);
    if !(1..=4000).contains(&w) || !(1..=4000).contains(&h) {
        return Err(invalid());
    }
    Ok((w, h))
}

/// The lowercased extension, kept short and alphanumeric so it cannot shape a path.
fn extension_of(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("")
        .chars()
        .take(10)
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

async fn text(part: axum::extract::multipart::Field<'_>) -> Result<String, Error> {
    part.text()
        .await
        .map_err(|e| Error::BadRequest(format!("the form value was cut short: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_bounded() {
        assert_eq!(parse_size("400x400").unwrap(), (400, 400));
        assert!(parse_size("0x400").is_err());
        assert!(parse_size("9000x400").is_err());
        assert!(parse_size("400").is_err());
        assert!(parse_size("../x").is_err());
    }

    #[test]
    fn extensions_cannot_shape_a_path() {
        assert_eq!(extension_of("photo.JPG"), "jpg");
        assert_eq!(extension_of("a/b.tar.gz"), "gz");
        assert_eq!(extension_of("no dot"), "");
        assert_eq!(extension_of("x./../../etc"), "etc");
    }
}
