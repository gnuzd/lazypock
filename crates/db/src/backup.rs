//! Backup archives: one zip holding the schema, the records and the media-library
//! rows.
//!
//! ```text
//! lazypock-backup.zip
//! ├── manifest.json            format, version, per-collection row counts
//! ├── schema.json              { "collections": [...] } — definitions, no records
//! ├── data/<collection>.ndjson  one JSON object per line, one line per record
//! └── files.ndjson              `_files` rows, no bytes
//! ```
//!
//! `manifest.json` is written **first**, so Studio previews an archive by reading one
//! entry instead of unpacking it.
//!
//! Export streams: counts are read first (they go in the manifest), then every
//! collection is read a page at a time and written as it is read. Only one page of
//! one collection is ever in memory.
//!
//! # What makes a restore safe
//!
//! 1. **An import deletes only what it was asked to.** A collection or field the
//!    archive does not mention is left alone, unless the caller set
//!    [`ImportOptions::delete_missing`].
//! 2. **An import never touches a system collection or a built-in column.** The
//!    `_`-prefixed tables and `id`/`created`/`updated` (and an auth collection's
//!    password/token columns) are the server's own machinery; an archive that names
//!    them is reported and skipped, never applied.
//!
//! Records are written through [`records::create_as`] / [`records::update_as`] as
//! the owner, so a restore gets the same validation a normal write does. Credentials
//! are not exported: `password_hash` and `token_key` are never in [`records::list`],
//! so imported users must reset their password.

use std::collections::HashSet;
use std::io::{Read, Seek, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::PgExt;
use crate::ident::Ident;
use crate::params::typed;
use crate::pool::Db;
use crate::records::{self, ListParams};
use crate::rls::{self, RequestContext};
use crate::schema::{self, Collection};
use crate::store::SchemaStore;
use lazypock_core::{Error, Result};

/// The `format` value that identifies a lazypock archive.
pub const FORMAT: &str = "lazypock-archive";

/// The archive format version this module writes and accepts.
pub const VERSION: u32 = 1;

/// The entry a client reads first, without unpacking the rest.
pub const MANIFEST_ENTRY: &str = "manifest.json";

/// The entry holding collection definitions.
pub const SCHEMA_ENTRY: &str = "schema.json";

/// The directory holding per-collection record data.
pub const DATA_PREFIX: &str = "data/";

/// The entry holding media-library rows.
pub const FILES_ENTRY: &str = "files.ndjson";

fn bad(msg: impl Into<String>) -> Error {
    Error::BadRequest(msg.into())
}

fn io_err(e: std::io::Error) -> Error {
    Error::Internal(format!("archive i/o: {e}"))
}

/// Whether a table belongs to lazypock rather than to the user.
pub fn is_system(name: &str) -> bool {
    name.starts_with('_')
}

/// What an export wrote.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub collections: usize,
    pub records: u64,
    pub files: u64,
}

/// What an import did.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub collections_created: usize,
    pub collections_updated: usize,
    pub records_created: u64,
    pub records_updated: u64,
    pub files: u64,
    /// Everything deliberately left alone, one line each.
    pub notes: Vec<String>,
}

/// What an import may remove. Nothing, by default.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImportOptions {
    /// Drop user collections and fields the archive leaves out.
    pub delete_missing: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    pub collections: Vec<ManifestCollection>,
    pub files: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestCollection {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub records: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct SchemaFile {
    collections: Vec<Collection>,
}

/// The user's collections, in name order.
async fn user_collections(db: &Db) -> Result<Vec<Collection>> {
    let conn = db.conn().await?;
    let client: &tokio_postgres::Client = &conn;
    let mut all = schema::load_all(client).await?;
    all.retain(|c| !is_system(c.name.as_str()));
    Ok(all)
}

async fn count(db: &Db, c: &Collection) -> Result<u64> {
    let p = records::list_as(
        db,
        c,
        &RequestContext::owner(),
        &ListParams {
            page: 1,
            per_page: 1,
            ..Default::default()
        },
    )
    .await?;
    Ok(p.total_items.max(0) as u64)
}

/// The `_files` rows as they sit in the table, so a restore keeps every column.
async fn file_rows(db: &Db) -> Result<Vec<Value>> {
    let mut conn = db.conn().await?;
    let tx = rls::begin_owner(&mut conn).await?;
    let rows = tx
        .query_typed("select to_jsonb(f) from _files f order by f.id", &[])
        .await
        .pg()?;
    tx.commit().await.pg()?;
    Ok(rows.iter().map(|r| r.get::<_, Value>(0)).collect())
}

/// A UTC timestamp the archive can carry: `2026-12-09T15:00:00Z`.
async fn timestamp(db: &Db) -> Result<String> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select to_char(now() at time zone 'utc', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
            &[],
        )
        .await
        .pg()?;
    Ok(rows.first().map(|r| r.get(0)).unwrap_or_default())
}

/// Write a complete archive into `out`.
///
/// Blocks on `Write`, which is why callers that stream hand it a sink that never
/// blocks; the database side is awaited normally.
pub async fn export<W: Write>(db: &Db, out: W) -> Result<Summary> {
    let collections = user_collections(db).await?;

    let mut manifest = Manifest {
        format: FORMAT.to_string(),
        version: VERSION,
        created_at: timestamp(db).await?,
        collections: Vec::with_capacity(collections.len()),
        files: 0,
    };
    let mut total = 0u64;
    for c in &collections {
        let records = count(db, c).await?;
        total += records;
        manifest.collections.push(ManifestCollection {
            name: c.name.to_string(),
            ty: c.ty.as_str().to_string(),
            records,
        });
    }
    let files = file_rows(db).await?;
    manifest.files = files.len() as u64;

    let mut zip = ZipWriter::new_stream(out);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        // Sizes are unknown while streaming, and zip64 costs nothing to enable.
        .large_file(true);

    let write_json = |zip: &mut ZipWriter<_>, name: &str, value: &Value| -> Result<()> {
        let bytes =
            serde_json::to_vec(value).map_err(|e| Error::Internal(format!("{name}: {e}")))?;
        zip.start_file(name, options)
            .map_err(|e| io_err(e.into()))?;
        zip.write_all(&bytes).map_err(io_err)?;
        Ok(())
    };

    write_json(
        &mut zip,
        MANIFEST_ENTRY,
        &serde_json::to_value(&manifest).map_err(|e| Error::Internal(e.to_string()))?,
    )?;
    write_json(
        &mut zip,
        SCHEMA_ENTRY,
        &serde_json::to_value(SchemaFile {
            collections: collections.clone(),
        })
        .map_err(|e| Error::Internal(e.to_string()))?,
    )?;

    let owner = RequestContext::owner();
    let per_page = records::MAX_PER_PAGE;
    for c in &collections {
        zip.start_file(format!("{DATA_PREFIX}{}.ndjson", c.name), options)
            .map_err(|e| io_err(e.into()))?;
        let mut page = 1;
        loop {
            let p = records::list_as(
                db,
                c,
                &owner,
                &ListParams {
                    page,
                    per_page,
                    ..Default::default()
                },
            )
            .await?;
            for item in &p.items {
                serde_json::to_writer(&mut zip, item)
                    .map_err(|e| Error::Internal(e.to_string()))?;
                zip.write_all(b"\n").map_err(io_err)?;
            }
            if i64::from(page) * i64::from(per_page) >= p.total_items {
                break;
            }
            page += 1;
        }
    }

    zip.start_file(FILES_ENTRY, options)
        .map_err(|e| io_err(e.into()))?;
    for row in &files {
        serde_json::to_writer(&mut zip, row).map_err(|e| Error::Internal(e.to_string()))?;
        zip.write_all(b"\n").map_err(io_err)?;
    }

    zip.finish().map_err(|e| io_err(e.into()))?;
    Ok(Summary {
        collections: collections.len(),
        records: total,
        files: manifest.files,
    })
}

fn read_entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Option<Vec<u8>>> {
    match zip.by_name(name) {
        Ok(mut file) => {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf).map_err(io_err)?;
            Ok(Some(buf))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(e) => Err(bad(format!("{name}: {e}"))),
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(name: &str, bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|e| bad(format!("{name}: {e}")))
}

/// A collection definition without the columns lazypock owns: creating one re-adds
/// them, and an import must never declare or drop them.
fn declared(c: &Collection) -> Collection {
    let mut copy = c.clone();
    copy.fields.retain(|f| {
        let name = f.name.as_str();
        !schema::SYSTEM_FIELDS.contains(&name)
            && !(c.ty.is_auth() && schema::AUTH_COLUMNS.contains(&name))
    });
    copy
}

/// Apply one archive collection definition over what the server already has.
async fn apply_definition(
    store: &SchemaStore,
    incoming: &Collection,
    opts: &ImportOptions,
    report: &mut Report,
) -> Result<()> {
    let incoming = declared(incoming);
    let name = incoming.name.clone();
    let existing = store.get(name.as_str()).map(|c| c.as_ref().clone());

    let Some(existing) = existing else {
        store.create(&incoming).await?;
        report.collections_created += 1;
        return Ok(());
    };

    if existing.ty != incoming.ty {
        report.notes.push(format!(
            "{}: kept as `{}`, the archive says `{}`",
            name,
            existing.ty.as_str(),
            incoming.ty.as_str()
        ));
        return Ok(());
    }

    if existing.rules != incoming.rules {
        store.set_rules(&name, &incoming.rules).await?;
    }
    if existing.options != incoming.options {
        store.set_options(&name, &incoming.options).await?;
    }

    let want: HashSet<&str> = incoming.fields.iter().map(|f| f.name.as_str()).collect();
    let have: HashSet<&str> = existing.fields.iter().map(|f| f.name.as_str()).collect();

    for field in &incoming.fields {
        match existing.fields.iter().find(|f| f.name == field.name) {
            None => {
                store.add_field(&name, field).await?;
            }
            Some(current) if current.ty != field.ty || current.options != field.options => {
                store.update_field(&name, field).await?;
            }
            Some(_) => {}
        }
    }

    for field in &existing.fields {
        let field_name = field.name.as_str();
        if want.contains(field_name) || schema::SYSTEM_FIELDS.contains(&field_name) {
            continue;
        }
        if opts.delete_missing {
            store.drop_field(&name, &field.name).await?;
        } else if !have.is_empty() {
            report.notes.push(format!(
                "{}: field `{field_name}` is not in the archive, kept",
                name
            ));
        }
    }

    report.collections_updated += 1;
    Ok(())
}

/// Upsert one record by id, through the same validation a normal write gets.
async fn put_record(db: &Db, store: &SchemaStore, name: &str, body: &Value, report: &mut Report) {
    let Some(c) = store.get(name) else {
        report
            .notes
            .push(format!("{name}: not in the schema, records skipped"));
        return;
    };
    let Some(id) = body.get("id").and_then(Value::as_str).map(str::to_string) else {
        report
            .notes
            .push(format!("{name}: a record without an `id` was skipped"));
        return;
    };
    // `id` places the record; `created` and `updated` are the server's to write and
    // would be rejected as unknown columns.
    let mut body = body.clone();
    if let Some(fields) = body.as_object_mut() {
        fields.remove("created");
        fields.remove("updated");
    }
    let ctx = RequestContext::owner();
    let result = match records::exists_as(db, &c, &ctx, &id).await {
        Ok(true) => records::update_as(db, &c, &ctx, &id, &body, &[])
            .await
            .map(|_| report.records_updated += 1),
        Ok(false) => records::create_as(db, &c, &ctx, &body, &[])
            .await
            .map(|_| report.records_created += 1),
        Err(e) => Err(e),
    };
    if let Err(e) = result {
        report.notes.push(format!("{name}/{id}: {e}"));
    }
}

async fn import_files(db: &Db, rows: &[Value], report: &mut Report) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut conn = db.conn().await?;
    let tx = rls::begin_owner(&mut conn).await?;
    for row in rows {
        if row.get("id").and_then(Value::as_str).is_none() {
            continue;
        }
        let text = row.to_string();
        tx.query_typed(
            "insert into _files select * from jsonb_populate_record(null::_files, $1::text::jsonb) \
             on conflict (id) do nothing",
            &[typed!(text, TEXT)],
        )
        .await
        .pg()?;
        report.files += 1;
    }
    tx.commit().await.pg()?;
    Ok(())
}

/// Read an archive and apply it. `reader` must support seeking, so callers hand over
/// a file (or a `Cursor`) rather than a socket.
pub async fn import<R: Read + Seek>(
    db: &Db,
    store: &SchemaStore,
    reader: R,
    opts: &ImportOptions,
) -> Result<Report> {
    let mut zip = ZipArchive::new(reader).map_err(|e| bad(format!("not a zip archive: {e}")))?;

    let manifest_bytes = read_entry(&mut zip, MANIFEST_ENTRY)?
        .ok_or_else(|| bad(format!("{MANIFEST_ENTRY} is missing")))?;
    let manifest: Manifest = parse_json(MANIFEST_ENTRY, &manifest_bytes)?;
    if manifest.format != FORMAT {
        return Err(bad(format!(
            "{MANIFEST_ENTRY}: `{}` is not a lazypock archive",
            manifest.format
        )));
    }
    if manifest.version > VERSION {
        return Err(bad(format!(
            "{MANIFEST_ENTRY}: version {} is newer than this server ({VERSION})",
            manifest.version
        )));
    }

    let schema_bytes = read_entry(&mut zip, SCHEMA_ENTRY)?
        .ok_or_else(|| bad(format!("{SCHEMA_ENTRY} is missing")))?;
    let incoming: SchemaFile = parse_json(SCHEMA_ENTRY, &schema_bytes)?;

    let mut report = Report::default();
    let mut named: HashSet<String> = HashSet::new();

    for collection in &incoming.collections {
        let name = collection.name.to_string();
        if is_system(&name) {
            report
                .notes
                .push(format!("{name}: system collection, skipped"));
            continue;
        }
        named.insert(name.clone());
        if let Err(e) = apply_definition(store, collection, opts, &mut report).await {
            report.notes.push(format!("{name}: {e}"));
        }
    }

    // `data/<collection>.ndjson`, one record per line.
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| io_err(e.into()))?;
        let name = file.name().map_err(|e| io_err(e.into()))?.to_string();
        if let Some(collection) = name.strip_prefix(DATA_PREFIX) {
            let collection = collection.trim_end_matches(".ndjson").to_string();
            let mut buf = Vec::new();
            file.read_to_end(&mut buf).map_err(io_err)?;
            entries.push((collection, buf));
        }
    }
    for (name, bytes) in entries {
        if is_system(&name) {
            report
                .notes
                .push(format!("{name}: system collection, skipped"));
            continue;
        }
        for line in bytes.split(|b| *b == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<Value>(line) {
                Ok(body) => put_record(db, store, &name, &body, &mut report).await,
                Err(e) => report
                    .notes
                    .push(format!("{name}: a line could not be read ({e})")),
            }
        }
    }

    if let Some(bytes) = read_entry(&mut zip, FILES_ENTRY)? {
        let mut rows = Vec::new();
        for line in bytes.split(|b| *b == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<Value>(line) {
                Ok(row) => rows.push(row),
                Err(e) => report.notes.push(format!("{FILES_ENTRY}: {e}")),
            }
        }
        import_files(db, &rows, &mut report).await?;
    }

    if opts.delete_missing {
        for c in user_collections(db).await? {
            let name = c.name.to_string();
            if named.contains(&name) {
                continue;
            }
            if let Ok(ident) = Ident::new(&name) {
                store.delete(&ident).await?;
                report.notes.push(format!(
                    "{name}: deleted, the archive has no such collection"
                ));
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_collections_are_prefixed() {
        assert!(is_system("_files"));
        assert!(!is_system("posts"));
    }

    #[test]
    fn declared_drops_the_columns_the_server_owns() {
        let mut c = Collection::new("users", crate::types::CollectionType::Auth).unwrap();
        c.fields
            .push(crate::schema::Field::new("id", crate::types::FieldType::Text).unwrap());
        c.fields.push(
            crate::schema::Field::new("password_hash", crate::types::FieldType::Text).unwrap(),
        );
        c.fields
            .push(crate::schema::Field::new("title", crate::types::FieldType::Text).unwrap());
        let declared = declared(&c);
        let names: Vec<&str> = declared.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["title"]);
    }
}
