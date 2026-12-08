//! The media library rows: `_files` holds one row per stored object.
//!
//! This module owns the table only. Bytes live behind [`lazypock_files::Files`],
//! and `crates/api/src/routes/files.rs` ties the two together: database first,
//! storage second, so a row never points at a missing object.

use crate::error::PgExt;
use crate::params::typed;
use crate::pool::Db;
use crate::rls::{self, RequestContext};
use crate::schema::Collection;
use crate::types::{CollectionType, FieldType};
use lazypock_core::id::new_id;
use lazypock_core::Result;
use serde::Serialize;
use serde_json::Value;
use tokio_postgres::{GenericClient, Row};

#[derive(Clone, Debug, Serialize)]
pub struct FileRow {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size: i64,
    pub storage_path: String,
    /// Preset or `WxH` key => storage key, so a served URL never changes shape.
    pub variants: Value,
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// The record this file belongs to; empty for a library upload.
    pub collection: String,
    pub record: String,
    pub field: String,
    pub origin: String,
}

const COLUMNS: &str = concat!(
    "id, filename, mime_type, size, storage_path, variants, width, height, ",
    "collection_name, record_id, field_name, origin"
);

fn from_row(r: &Row) -> FileRow {
    FileRow {
        id: r.get("id"),
        filename: r.get("filename"),
        mime_type: r.get("mime_type"),
        size: r.get("size"),
        storage_path: r.get("storage_path"),
        variants: r.get("variants"),
        width: r.get("width"),
        height: r.get("height"),
        collection: r.get("collection_name"),
        record: r.get("record_id"),
        field: r.get("field_name"),
        origin: r.get("origin"),
    }
}

/// A row about to be stored; the id is generated here, as everywhere else.
pub struct NewFile<'a> {
    pub filename: &'a str,
    pub extension: &'a str,
    pub mime_type: &'a str,
    pub size: i64,
    pub storage_path: &'a str,
    pub collection_name: &'a str,
    pub record_id: &'a str,
    pub field_name: &'a str,
    pub origin: &'a str,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub uploaded_by: &'a str,
}

/// The id the caller should use for `storage_path`, since the row needs both.
pub fn next_id() -> String {
    new_id()
}

pub async fn insert(db: &Db, f: &NewFile<'_>, id: &str) -> Result<FileRow> {
    let client = db.conn().await?;
    let sql = format!(
        "insert into \"_files\" (\"id\", \"filename\", \"extension\", \"mime_type\", \"size\", \
         \"storage_path\", \"collection_name\", \"record_id\", \"field_name\", \"origin\", \
         \"width\", \"height\", \"uploaded_by\", \"status\", \"attached_at\") \
         values ($1::text, $2::text, $3::text, $4::text, $5::bigint, $6::text, $7::text, \
         $8::text, $9::text, $10::text, $11::integer, $12::integer, $13::text, \
         case when $7::text = '' then 'pending' else 'ready' end, \
         case when $7::text = '' then null else now() end) \
         returning {COLUMNS}"
    );
    let size: i64 = f.size;
    let width: Option<i32> = f.width;
    let height: Option<i32> = f.height;
    let params: [(
        &(dyn tokio_postgres::types::ToSql + Sync),
        tokio_postgres::types::Type,
    ); 13] = [
        typed!(id, TEXT),
        typed!(f.filename, TEXT),
        typed!(f.extension, TEXT),
        typed!(f.mime_type, TEXT),
        typed!(size, INT8),
        typed!(f.storage_path, TEXT),
        typed!(f.collection_name, TEXT),
        typed!(f.record_id, TEXT),
        typed!(f.field_name, TEXT),
        typed!(f.origin, TEXT),
        typed!(width, INT4),
        typed!(height, INT4),
        typed!(f.uploaded_by, TEXT),
    ];
    let rows = client
        .query_typed(&sql, &params)
        .await
        .map_err(crate::error::pg_error)?;
    rows.first()
        .map(from_row)
        .ok_or_else(|| lazypock_core::Error::Internal("the file row was not written".to_string()))
}

/// The row a record field points at.
pub async fn find(
    db: &Db,
    collection: &str,
    record: &str,
    field: &str,
    filename: &str,
) -> Result<Option<FileRow>> {
    let client = db.conn().await?;
    let sql = format!(
        "select {COLUMNS} from \"_files\" where \"collection_name\" = $1::text \
         and \"record_id\" = $2::text and \"field_name\" = $3::text and \"filename\" = $4::text"
    );
    let rows = client
        .query_typed(
            &sql,
            &[
                typed!(collection, TEXT),
                typed!(record, TEXT),
                typed!(field, TEXT),
                typed!(filename, TEXT),
            ],
        )
        .await
        .map_err(crate::error::pg_error)?;
    Ok(rows.first().map(from_row))
}

/// The row a served URL points at: names embed a random id, so one is one file.
pub async fn by_name(db: &Db, filename: &str) -> Result<Option<FileRow>> {
    let client = db.conn().await?;
    let sql = format!("select {COLUMNS} from \"_files\" where \"filename\" = $1::text");
    let rows = client
        .query_typed(&sql, &[typed!(filename, TEXT)])
        .await
        .map_err(crate::error::pg_error)?;
    Ok(rows.first().map(from_row))
}

/// Uploads the library holds — files no record owns yet — newest first.
pub async fn library(db: &Db, limit: u32, offset: u32) -> Result<(Vec<FileRow>, u64)> {
    let client = db.conn().await?;
    let sql = format!(
        "select {COLUMNS} from \"_files\" where \"origin\" = 'library' and \"collection_name\" = '' \
         order by \"created_at\" desc, \"id\" desc limit $1::bigint offset $2::bigint"
    );
    let (limit, offset): (i64, i64) = (limit.into(), offset.into());
    let rows = client
        .query_typed(&sql, &[typed!(limit, INT8), typed!(offset, INT8)])
        .await
        .map_err(crate::error::pg_error)?;
    let counted = client
        .query_typed(
            "select count(*) from \"_files\" where \"origin\" = 'library' and \"collection_name\" = ''",
            &[],
        )
        .await
        .map_err(crate::error::pg_error)?;
    let total: i64 = counted.first().map(|r| r.get(0)).unwrap_or(0);
    Ok((rows.iter().map(from_row).collect(), total as u64))
}

/// Drop a row whose bytes could not be written; the trigger queues the cleanup.
pub async fn remove(db: &crate::pool::Db, id: &str) -> Result<()> {
    let conn = db.conn().await?;
    conn.query_typed(
        "delete from \"_files\" where \"id\" = $1::text",
        &[typed!(id, TEXT)],
    )
    .await
    .pg()?;
    Ok(())
}

/// Remember where a generated variant was written.
pub async fn set_variant(db: &Db, id: &str, size: &str, key: &str) -> Result<()> {
    let client = db.conn().await?;
    client
        .query_typed(
            "update \"_files\" set \"variants\" = \"variants\" || jsonb_build_object($2::text, $3::text), \
             \"updated_at\" = now() where \"id\" = $1::text",
            &[typed!(id, TEXT), typed!(size, TEXT), typed!(key, TEXT)],
        )
        .await
        .pg()?;
    Ok(())
}

/// The file names a record holds, field by field.
pub fn names(c: &Collection, row: &Value) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for field in c.fields.iter().filter(|f| f.ty == FieldType::File) {
        let value = row.get(field.name.as_str());
        let names: Vec<String> = match value {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
            _ => continue,
        };
        if !names.is_empty() {
            out.push((field.name.as_str().to_string(), names));
        }
    }
    out
}

/// Attaches the files a record holds to that record: a file is exactly as visible
/// as the record naming it, so it must belong to one. A file already attached to
/// another record stays there (`check_refs` refuses that earlier).
pub async fn adopt<C: GenericClient>(
    client: &C,
    c: &Collection,
    id: &str,
    row: &Value,
) -> Result<()> {
    let collection = c.name.as_str();
    for (field, names) in names(c, row) {
        for name in names {
            client
                .query_typed(
                    "update \"_files\" set \"collection_name\" = $1::text, \"record_id\" = $2::text, \
                     \"field_name\" = $3::text, \"status\" = 'ready', \
                     \"attached_at\" = coalesce(\"attached_at\", now()), \"updated_at\" = now() \
                     where \"filename\" = $4::text and \"collection_name\" = ''",
                    &[
                        typed!(collection, TEXT),
                        typed!(id, TEXT),
                        typed!(field, TEXT),
                        typed!(name, TEXT),
                    ],
                )
                .await
                .pg()?;
        }
    }
    Ok(())
}

/// The files a record owned go with it; the `_files_deleted` trigger queues their
/// bytes for the reaper.
pub async fn release<C: GenericClient>(client: &C, c: &Collection, id: &str) -> Result<usize> {
    let collection = c.name.as_str();
    let rows = client
        .query_typed(
            "delete from \"_files\" where \"collection_name\" = $1::text and \"record_id\" = $2::text \
             returning \"id\"",
            &[typed!(collection, TEXT), typed!(id, TEXT)],
        )
        .await
        .pg()?;
    Ok(rows.len())
}

/// The `_files` columns a file rule may name; a rule compiles like a collection rule.
fn rule_schema() -> Collection {
    let mut c = Collection::new("files", CollectionType::Base).expect("a constant name");
    let mut add = |name: &str, ty: FieldType| {
        c.fields
            .push(crate::schema::Field::new(name, ty).expect("constant names"));
    };
    add("id", FieldType::Text);
    add("filename", FieldType::Text);
    add("collection_name", FieldType::Text);
    add("record_id", FieldType::Text);
    add("field_name", FieldType::Text);
    add("mime_type", FieldType::Text);
    add("origin", FieldType::Text);
    add("status", FieldType::Text);
    add("uploaded_by", FieldType::Text);
    add("size", FieldType::Number);
    add("width", FieldType::Number);
    add("height", FieldType::Number);
    add("created_at", FieldType::Date);
    add("updated_at", FieldType::Date);
    c
}

/// Whether `rule` lets this request through. `None` = nobody but the server, `""` =
/// everyone, anything else is a filter over the `_files` columns; `filename` narrows
/// it to one file (a permission check for an upload passes `None`).
pub async fn rule_allows(
    db: &Db,
    ctx: &RequestContext,
    rule: Option<&str>,
    filename: Option<&str>,
) -> Result<bool> {
    let Some(predicate) = rls::rule_predicate(&rule_schema(), rule)? else {
        return Ok(false);
    };
    let mut conn = db.conn().await?;
    let tx = rls::begin(&mut conn, ctx).await?;
    // The rule is the whole check, so the row has to be visible: `_files` keeps the
    // caller's settings (`@request.auth.*`) but reads as the owner.
    rls::assume_owner(&tx).await?;
    let sql = match filename {
        Some(_) => {
            format!("select 1 from \"_files\" where \"filename\" = $1::text and ({predicate})")
        }
        None => format!("select 1 where ({predicate})"),
    };
    let name = filename.map(str::to_string);
    let mut params: Vec<(
        &(dyn tokio_postgres::types::ToSql + Sync),
        tokio_postgres::types::Type,
    )> = Vec::new();
    if let Some(name) = &name {
        params.push((name, tokio_postgres::types::Type::TEXT));
    }
    let found = tx
        .query_typed(&sql, &params)
        .await
        .map_err(crate::error::pg_error)?;
    tx.commit().await.pg()?;
    Ok(!found.is_empty())
}
