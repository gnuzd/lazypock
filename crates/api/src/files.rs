//! Upload, list and read for `_files`, shared by `/api/files` and the studio RPCs.
//!
//! A library upload has no collection, record or field; one attached to a record
//! carries all three. The stored key is `{dir}/{id}.{extension}`, and a name is
//! `{id}.{extension}`, so a URL can never be guessed past the id.

use serde_json::Value;

use lazypock_core::Error;
use lazypock_db::Collection;
use lazypock_db::error::PgExt;
use lazypock_db::files::{self, FileRow, NewFile};
use lazypock_db::records;
use lazypock_db::rls::RequestContext;
use lazypock_db::settings;

use crate::state::AppState;

/// One upload may be this large; axum defaults to 2 MiB and gRPC to 4 MiB.
pub const MAX_UPLOAD: usize = 32 * 1024 * 1024;

/// A single upload. Everything is borrowed from the request.
pub struct Upload<'a> {
    pub bytes: &'a [u8],
    pub filename: &'a str,
    pub mime_type: &'a str,
    pub collection: &'a str,
    pub record: &'a str,
    pub field: &'a str,
}

/// Writes the bytes and the row for them; the row never outlives its bytes.
pub async fn store(state: &AppState, upload: Upload<'_>) -> Result<FileRow, Error> {
    if upload.bytes.is_empty() {
        return Err(Error::BadRequest("the uploaded file is empty".into()));
    }

    let id = files::next_id();
    let extension = extension_of(upload.filename);
    let stored = if extension.is_empty() {
        id.clone()
    } else {
        format!("{id}.{extension}")
    };
    let dir = if upload.collection.is_empty() {
        "_library"
    } else {
        upload.collection
    };
    let key = format!("{dir}/{stored}");
    let size = upload.bytes.len() as i64;
    let (width, height) = lazypock_files::probe(upload.bytes)
        .map(|(w, h)| (Some(w as i32), Some(h as i32)))
        .unwrap_or((None, None));

    let row = files::insert(
        &state.db,
        &NewFile {
            filename: &stored,
            extension: &extension,
            mime_type: upload.mime_type,
            size,
            storage_path: &key,
            collection_name: upload.collection,
            record_id: upload.record,
            field_name: upload.field,
            origin: if upload.collection.is_empty() {
                "library"
            } else {
                "field"
            },
            width,
            height,
            uploaded_by: "",
        },
        &id,
    )
    .await?;

    if let Err(e) = state.files.save(&key, upload.bytes).await {
        // The row must not outlive its bytes: queue it for the reaper instead.
        let _ = files::remove(&state.db, &id).await;
        return Err(e);
    }

    Ok(row)
}

/// The library page: newest uploads first.
pub async fn library(
    state: &AppState,
    per_page: u32,
    offset: u32,
) -> Result<(Vec<FileRow>, u64), Error> {
    Ok(files::library(&state.db, per_page, offset).await?)
}

/// A library file by name, or `NotFound`.
pub async fn by_name(state: &AppState, name: &str) -> Result<FileRow, Error> {
    files::by_name(&state.db, name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("no file {name:?}")))
}

/// The records still holding `name`, as `collection.field`: a delete must not
/// leave a record pointing at a file nobody can fetch.
///
/// An attached file names its record in the row, so the answer is the row itself.
pub async fn references(state: &AppState, name: &str) -> Result<Vec<String>, Error> {
    let row = by_name(state, name).await?;
    Ok(if row.record.is_empty() {
        Vec::new()
    } else {
        vec![format!("{}.{}", row.collection, row.field)]
    })
}

/// Whether this request may read `row`. An attached file is as public as the record
/// naming it — the same `viewRule` a `GET` of that record runs — and a library upload
/// as the `files.rules` setting. Either way the check runs here, not in RLS: a policy
/// on `_files` cannot see the record that names the file.
pub async fn authorize(
    state: &AppState,
    row: &FileRow,
    ctx: &RequestContext,
) -> Result<bool, Error> {
    if row.record.is_empty() {
        let rules = settings::file_rules(&state.db).await?;
        return Ok(
            files::rule_allows(&state.db, ctx, rules.read.as_deref(), Some(&row.filename)).await?,
        );
    }
    let Some(collection) = state.schemas.get(&row.collection) else {
        return Ok(false);
    };
    match records::view_as(&state.db, &collection, ctx, &row.record, &[]).await {
        Ok(Some(record)) if holds(&collection, &row.field, &record, &row.filename) => Ok(true),
        Ok(_) | Err(Error::Forbidden(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether the record still names `name` in that field, so a reused name cannot be
/// served on the strength of a record that moved on.
fn holds(c: &Collection, field: &str, record: &Value, name: &str) -> bool {
    let Some(f) = c.fields.iter().find(|f| f.name.as_str() == field) else {
        return false;
    };
    match record.get(f.name.as_str()) {
        Some(Value::String(s)) => s == name,
        Some(Value::Array(items)) => items.iter().any(|v| v.as_str() == Some(name)),
        _ => false,
    }
}

/// Deletes a library file and its variants. Refused while a record still names it.
pub async fn delete(state: &AppState, name: &str) -> Result<(), Error> {
    let row = by_name(state, name).await?;
    let holders = references(state, name).await?;
    if !holders.is_empty() {
        return Err(Error::BadRequest(format!(
            "{} still holds {name:?}; give those records another file first",
            holders.join(", ")
        )));
    }
    // Variants are copies of this file, so nothing else points at them.
    for key in row
        .variants
        .as_object()
        .into_iter()
        .flat_map(|map| map.values())
        .filter_map(|v| v.as_str())
    {
        state.files.delete(key).await?;
    }
    state.files.delete(&row.storage_path).await?;
    files::remove(&state.db, &row.id).await?;
    // The row is gone, so its trigger queued the bytes; this delete already removed
    // them, and draining now keeps the queue from growing on a quiet instance.
    reap(state).await?;
    Ok(())
}

/// Drains `_file_deletions`, the queue a `_files` delete fills: bytes go, then the
/// queue row, so an object is never removed while a row still points at it.
///
/// shortcut: a storage failure retries forever, backing off up to ten minutes; give
/// up (and log loudly) once a backend can be gone for longer than that.
pub async fn reap(state: &AppState) -> Result<usize, Error> {
    let conn = state.db.conn().await?;
    let due = conn
        .query_typed(
            r#"select "id", "storage_path", "variants" from "_file_deletions"
               where "next_try_at" <= now() order by "id" limit 100"#,
            &[],
        )
        .await
        .pg()?;
    let mut done = 0;
    for row in &due {
        // An i64 straight from the queue: safe to inline, and a statement with no
        // parameters survives a transaction-mode pooler (see `lazypock_db::params`).
        let id: i64 = row.get(0);
        let key: String = row.get(1);
        let variants: Value = row.get(2);
        let keys = variants
            .as_object()
            .into_iter()
            .flat_map(|map| map.values())
            .filter_map(Value::as_str)
            .chain(std::iter::once(key.as_str()));
        let mut failure = None;
        for k in keys {
            if let Err(e) = state.files.delete(k).await {
                failure = Some(e);
                break;
            }
        }
        let sql = match failure {
            Some(e) => {
                tracing::warn!(%key, error = %e, "could not remove the bytes of a deleted file");
                format!(
                    "update \"_file_deletions\" set \"attempts\" = \"attempts\" + 1,\n                     \"next_try_at\" = now() + least(\"attempts\" + 1, 20) * interval '30 seconds'\n                     where \"id\" = {id}"
                )
            }
            None => {
                done += 1;
                format!("delete from \"_file_deletions\" where \"id\" = {id}")
            }
        };
        conn.query_typed(&sql, &[]).await.pg()?;
    }
    Ok(done)
}

/// The bytes to send: the original, or a `WxH` WebP copy built once and cached.
pub async fn read(
    state: &AppState,
    row: &FileRow,
    size: Option<&str>,
) -> Result<(String, Vec<u8>), Error> {
    let Some(size) = size.filter(|s| !s.is_empty()) else {
        let bytes = state.files.read(&row.storage_path).await?;
        return Ok((row.mime_type.clone(), bytes));
    };
    let (width, height) = parse_size(size)?;

    if let Some(key) = row.variants.get(size).and_then(|v| v.as_str()) {
        if let Ok(bytes) = state.files.read(key).await {
            return Ok(("image/webp".into(), bytes));
        }
    }

    let source = state.files.read(&row.storage_path).await?;
    let bytes = lazypock_files::variant(source, width, height).await?;
    let key = lazypock_files::variant_key(&row.storage_path, size);
    state.files.save(&key, &bytes).await?;
    files::set_variant(&state.db, &row.id, size, &key).await?;
    Ok(("image/webp".into(), bytes))
}

/// The URL a read can go to instead of through this server, when the backend can
/// hand one out. A variant that was never built has no URL yet: it has to be
/// generated here first.
pub async fn direct(state: &AppState, row: &FileRow, size: Option<&str>) -> Option<String> {
    let key = match size.filter(|s| !s.is_empty()) {
        Some(size) => row.variants.get(size).and_then(|v| v.as_str())?,
        None => &row.storage_path,
    };
    state.files.direct_url(key).await
}

/// `WxH` → `(400, 400)`; capped so one request cannot ask for a gigapixel copy.
pub fn parse_size(size: &str) -> Result<(u32, u32), Error> {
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

/// The URL a record holds: a library file is the short shape.
pub fn url(collection: &str, record: &str, field: &str, name: &str) -> String {
    if collection.is_empty() {
        return format!("/api/files/{name}");
    }
    format!("/api/files/{collection}/{record}/{field}/{name}")
}

/// What a client needs to show an upload, and the URL it can hand to a record.
pub fn item(row: &FileRow) -> serde_json::Value {
    serde_json::json!({
        "id": row.id,
        "name": row.filename,
        "mime": row.mime_type,
        "size": row.size,
        "width": row.width,
        "height": row.height,
        "url": url("", "", "", &row.filename),
    })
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
