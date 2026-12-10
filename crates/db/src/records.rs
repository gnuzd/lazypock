//! Reading records: filter + sort + pagination, under row-level security.
//!
//! Rows come back as JSON built by Postgres (`to_jsonb`), so this crate never
//! needs per-type decoding. Only [`Collection::visible_columns`] are selected:
//! credentials (`password_hash`, `token_key`) and hidden fields are never read.

use crate::error::PgExt;
use crate::filter::{self, Mode};
use crate::params::query_values;
use crate::pool::Db;
use crate::rls::{self, Action, RequestContext, Role};
use crate::schema::{Collection, Schema};
use crate::sort;
use crate::types::CollectionType;
use sea_query::{Expr, PostgresQueryBuilder, Query};
use serde::Serialize;
use tokio_postgres::GenericClient;

use lazypock_core::Result;

pub const MAX_PER_PAGE: u32 = 200;

/// One relation to fill in: the field that holds the id(s), and the collection those
/// ids name (`collectionName` in the field's options).
#[derive(Clone, Debug)]
pub struct Expand {
    pub field: String,
    /// `maxSelect > 1`: the row holds a list of ids, so the expansion is a list.
    pub multiple: bool,
    pub target: std::sync::Arc<Collection>,
    /// Comma-separated columns of the expanded record (`id` always included); `None` =
    /// every visible column.
    pub fields: Option<String>,
    /// Relations of the expanded record to fill in too (`user` under `post`).
    pub children: Vec<Expand>,
}

#[derive(Clone, Copy, Debug)]
pub struct ListParams<'a> {
    pub filter: Option<&'a str>,
    pub sort: Option<&'a str>,
    pub page: u32,
    pub per_page: u32,
    /// Comma-separated columns to return (`title,author`); `None` or `*` = all visible
    /// columns. `id` is always included. Unknown or hidden names are an error.
    pub fields: Option<&'a str>,
    /// Relations to fill in. Each row gets an `expand` object holding the records
    /// the relation ids name; empty = no expansion.
    pub expand: &'a [Expand],
    /// The schema, so a filter or a sort key may name a related record's field
    /// (`user.email`). `None` rejects dotted paths.
    pub schema: Option<&'a Schema>,
}

impl Default for ListParams<'_> {
    fn default() -> Self {
        ListParams {
            filter: None,
            sort: None,
            page: 1,
            per_page: 30,
            fields: None,
            expand: &[],
            schema: None,
        }
    }
}

const MAX_FIELDS_REQUESTED: usize = 50;

/// The columns a response will contain, in order. `id` first; every name must be a
/// column the caller may see (credentials and hidden fields never are).
pub fn resolve_fields<'a>(c: &'a Collection, spec: Option<&str>) -> Result<Vec<&'a str>> {
    let visible = c.visible_columns();
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty() && *s != "*") else {
        return Ok(visible);
    };
    let mut out: Vec<&str> = vec!["id"];
    for name in spec.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if out.len() > MAX_FIELDS_REQUESTED {
            return Err(crate::error::invalid_fields("too many fields"));
        }
        let Some(col) = visible.iter().find(|v| **v == name) else {
            return Err(crate::error::invalid_fields(format!(
                "unknown field {name:?}"
            )));
        };
        if !out.contains(col) {
            out.push(col);
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub page: u32,
    pub per_page: u32,
    pub total_items: i64,
    pub items: Vec<serde_json::Value>,
}

/// Run on a transaction from [`rls::begin`] with `Action::List`.
pub async fn list<C: GenericClient + Send + Sync>(
    client: &C,
    c: &Collection,
    p: &ListParams<'_>,
) -> Result<Page> {
    let per_page = p.per_page.clamp(1, MAX_PER_PAGE);
    let page = p.page.max(1);

    let cond = match p.filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => {
            let e = filter::parse(f)?;
            Some(match p.schema {
                Some(schema) => filter::compile_in(c, &e, schema, Mode::Bind)?,
                None => filter::compile(c, &e, Mode::Bind)?,
            })
        }
        None => None,
    };
    let order = sort::parse_in(c, p.sort, p.schema)?;
    let columns = resolve_fields(c, p.fields)?;

    let mut inner = Query::select();
    for col in &columns {
        inner.expr(Expr::cust(c.column_sql(col)));
    }
    inner.from(c.name.alias());
    let mut count = Query::select();
    count.expr(Expr::cust("count(*)")).from(c.name.alias());
    if let Some(cond) = cond {
        inner.and_where(cond.clone());
        count.and_where(cond);
    }
    for k in order {
        inner.order_by_expr(k.expr, k.order);
    }
    inner
        .limit(u64::from(per_page))
        .offset(u64::from(page - 1) * u64::from(per_page));

    let (isql, ivals) = inner.build(PostgresQueryBuilder);
    let rows = query_values(
        client,
        &format!("select to_jsonb(t) from ({isql}) as t"),
        &ivals,
    )
    .await?;
    let mut items: Vec<Value> = rows.iter().map(|r| r.get::<_, Value>(0)).collect();

    let (csql, cvals) = count.build(PostgresQueryBuilder);
    let total_items: i64 = query_values(client, &csql, &cvals).await?[0].get(0);

    // After the count: expansion reads as a `view`, which would change what the
    // count's own policies see.
    expand_items(client, &mut items, p.expand).await?;

    Ok(Page {
        page,
        per_page,
        total_items,
        items,
    })
}

/// The owner (the Studio) also sees and sets the auth columns the template hides from
/// everybody else — `verified` and `emailVisibility`. Nothing else changes: an
/// anonymous or signed-in caller still has no such column to read or write.
fn for_owner<'a>(c: &'a Collection, ctx: &RequestContext) -> std::borrow::Cow<'a, Collection> {
    if ctx.role != Role::Owner || !c.ty.is_auth() {
        return std::borrow::Cow::Borrowed(c);
    }
    let mut owned = c.clone();
    for f in &mut owned.fields {
        if matches!(f.name.as_str(), "verified" | "emailVisibility")
            && let Some(options) = f.options.as_object_mut()
        {
            options.remove("hidden");
        }
    }
    std::borrow::Cow::Owned(owned)
}

/// Whether a row with this id exists. Rules still apply; use it as the owner.
pub async fn exists_as(db: &Db, c: &Collection, ctx: &RequestContext, id: &str) -> Result<bool> {
    let c = for_owner(c, ctx);
    let c = c.as_ref();
    let mut conn = db.conn().await?;
    let tx = rls::begin(&mut conn, &ctx.clone().with_action(Action::List)).await?;
    let sql = format!(
        "select exists(select 1 from {} where \"id\" = $1::text)",
        c.name.quoted()
    );
    let rows = tx.query_typed(&sql, &[typed!(id, TEXT)]).await.pg()?;
    tx.commit().await.pg()?;
    Ok(rows.first().map(|r| r.get(0)).unwrap_or(false))
}

/// Convenience: one connection, one transaction, the right role and action.
pub async fn list_as(
    db: &Db,
    c: &Collection,
    ctx: &RequestContext,
    p: &ListParams<'_>,
) -> Result<Page> {
    let c = for_owner(c, ctx);
    let c = c.as_ref();
    let mut conn = db.conn().await?;
    let tx = rls::begin(&mut conn, &ctx.clone().with_action(Action::List)).await?;
    let page = list(&tx, c, p).await?;
    tx.commit().await.pg()?;
    Ok(page)
}

// ============================================================================
// Writes
// ============================================================================
//
// Every write runs on a transaction from `rls::begin` (role + `request.*` set), so
// Postgres enforces the collection's rules: `createRule` is the INSERT policy's
// WITH CHECK, `updateRule` / `deleteRule` their USING, and a row the caller may not
// touch is simply not there. The `*_as` wrappers do the whole begin/run/commit.
//
// Values travel as text with an explicit cast (`$2::text::bigint`) through
// `query_typed`, so nothing is prepared under a name (poolers) and no value is ever
// part of the SQL text.

use crate::error;
use crate::params::typed;
use crate::schema::{CREDENTIAL_COLUMNS, Field};
use crate::types::FieldType;
use lazypock_core::id::new_id;
use serde_json::{Map, Value, json};
use tokio_postgres::Transaction;

/// A column the caller supplies directly (credentials the API prepared), as
/// `(column, text value)`. Never taken from a request body.
pub type Extra<'a> = (&'a str, &'a str);

/// What a client may write: visible, non-credential fields of a type this crate can store.
fn writable(c: &Collection) -> Vec<&Field> {
    c.fields
        .iter()
        .filter(|f| {
            !f.hidden()
                && f.ty != FieldType::Password
                && !CREDENTIAL_COLUMNS.contains(&f.name.as_str())
                && f.ty.column_type(&f.options).is_ok()
        })
        .collect()
}

fn cast_for(f: &Field) -> &'static str {
    match f.ty.column_type(&f.options).unwrap_or("text") {
        "bigint" => "bigint",
        "double precision" => "double precision",
        "boolean" => "boolean",
        "timestamptz" => "timestamptz",
        "jsonb" => "jsonb",
        "text[]" => "text[]",
        _ => "text",
    }
}

fn bad(msg: impl std::fmt::Display) -> lazypock_core::Error {
    lazypock_core::Error::Validation(msg.to_string())
}

fn valid_email(s: &str) -> bool {
    s.len() <= 254
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        && s.split_once('@').is_some_and(|(l, d)| {
            !l.is_empty()
                && d.contains('.')
                && !d.starts_with('.')
                && !d.ends_with('.')
                && !d.contains('@')
        })
}

/// A select value must be one of `options.values`, when that list exists.
fn allowed_value(f: &Field, name: &str, value: &str) -> Result<()> {
    if let Some(allowed) = f.options.get("values").and_then(Value::as_array) {
        if !allowed.iter().any(|a| a.as_str() == Some(value)) {
            return Err(bad(format!("{name} is not one of the allowed values")));
        }
    }
    Ok(())
}

fn option_string<'a>(f: &'a Field, key: &str) -> Option<&'a str> {
    f.options
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn option_list<'a>(f: &'a Field, key: &str) -> Vec<&'a str> {
    f.options
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// `host` against `exceptDomains` / `onlyDomains`; `onlyDomains` wins.
fn domain_allowed(f: &Field, host: &str) -> bool {
    let listed = |entries: &[&str]| {
        entries
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
    };
    let only = option_list(f, "onlyDomains");
    if !only.is_empty() {
        return listed(&only);
    }
    !listed(&option_list(f, "exceptDomains"))
}

fn check_domains(f: &Field, name: &str, host: Option<&str>) -> Result<()> {
    match host {
        Some(host) if !domain_allowed(f, host) => {
            Err(bad(format!("{name} must be a domain that is not excluded")))
        }
        _ => Ok(()),
    }
}

/// Compile `options.pattern` and require a match.
fn check_pattern(f: &Field, name: &str, value: &str) -> Result<()> {
    let Some(pattern) = option_string(f, "pattern") else {
        return Ok(());
    };
    let re = regex::Regex::new(pattern)
        .map_err(|e| bad(format!("{name} has an invalid pattern: {e}")))?;
    if !re.is_match(value) {
        return Err(bad(format!("{name} does not match its pattern")));
    }
    Ok(())
}

/// A value generated from `options.autogeneratePattern`, e.g. `[a-z0-9]{30}`.
pub fn generate(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    // A cheap xorshift seeded from the clock: good enough for generated ids.
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    while i < chars.len() {
        if chars[i] != '[' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i + 1;
        let Some(end) = chars[start..]
            .iter()
            .position(|c| *c == ']')
            .map(|p| p + start)
        else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        let class: String = chars[start..end].iter().collect();
        let pool = expand_class(&class);
        i = end + 1;
        let mut count = 1;
        if chars.get(i) == Some(&'{') {
            let mut digits = String::new();
            let mut j = i + 1;
            while let Some(c) = chars.get(j) {
                if *c == '}' {
                    break;
                }
                digits.push(*c);
                j += 1;
            }
            count = digits.parse().unwrap_or(1);
            i = j + 1;
        }
        if pool.is_empty() {
            continue;
        }
        for _ in 0..count {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            out.push(pool[(seed % pool.len() as u64) as usize]);
        }
    }
    out
}

fn expand_class(class: &str) -> Vec<char> {
    let chars: Vec<char> = class.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let is_range = chars.get(i + 1) == Some(&'-') && i + 2 < chars.len();
        if is_range {
            let (from, to) = (chars[i] as u32, chars[i + 2] as u32);
            for c in from..=to {
                if let Some(c) = char::from_u32(c) {
                    out.push(c);
                }
            }
            i += 3;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// The text to bind for one field, `None` for SQL NULL.
fn field_text(f: &Field, v: &Value) -> Result<Option<String>> {
    let name = f.name.as_str();
    if v.is_null() {
        return if f.required {
            Err(bad(format!("{name} is required")))
        } else {
            Ok(None)
        };
    }
    let wrong = |expected: &str| bad(format!("{name} must be {expected}"));
    Ok(Some(match f.ty {
        FieldType::Text | FieldType::Editor => {
            let s = v.as_str().ok_or_else(|| wrong("a string"))?;
            if f.required && s.is_empty() {
                return Err(bad(format!("{name} is required")));
            }
            let length = s.chars().count() as u64;
            if let Some(min) = f.options.get("min").and_then(Value::as_u64) {
                if length < min {
                    return Err(bad(format!("{name} must be at least {min} characters")));
                }
            }
            if let Some(max) = f.options.get("max").and_then(Value::as_u64) {
                if length > max {
                    return Err(bad(format!("{name} must be at most {max} characters")));
                }
            }
            check_pattern(f, name, s)?;
            s.to_string()
        }
        FieldType::Email => {
            let s = v.as_str().ok_or_else(|| wrong("a string"))?.trim();
            if s.is_empty() && !f.required {
                return Ok(None);
            }
            if !valid_email(s) {
                return Err(bad(format!("{name} must be a valid email address")));
            }
            check_domains(f, name, s.rsplit_once('@').map(|(_, domain)| domain))?;
            s.to_string()
        }
        FieldType::Url => {
            let s = v.as_str().ok_or_else(|| wrong("a string"))?;
            let host = s
                .strip_prefix("https://")
                .or_else(|| s.strip_prefix("http://"));
            if s.is_empty() && !f.required {
                return Ok(None);
            }
            if !host.is_some_and(|h| {
                !h.is_empty() && !h.starts_with('/') && !s.chars().any(char::is_whitespace)
            }) {
                return Err(bad(format!("{name} must be an http(s) URL")));
            }
            check_domains(
                f,
                name,
                host.map(|h| h.split(['/', ':', '?', '#']).next().unwrap_or(h)),
            )?;
            s.to_string()
        }
        FieldType::Select if crate::types::is_multiple(&f.options) => {
            let items = v.as_array().ok_or_else(|| wrong("a list of strings"))?;
            if f.required && items.is_empty() {
                return Err(bad(format!("{name} is required")));
            }
            let max_select = f
                .options
                .get("maxSelect")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX);
            if items.len() as u64 > max_select {
                return Err(bad(format!("{name} allows at most {max_select} values")));
            }
            // Bound as text and cast to `text[]`: a Postgres array literal.
            let mut out = String::from("{");
            for (i, item) in items.iter().enumerate() {
                let s = item.as_str().ok_or_else(|| wrong("a list of strings"))?;
                allowed_value(f, name, s)?;
                if i > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&s.replace('\\', "\\\\").replace('"', "\\\""));
                out.push('"');
            }
            out.push('}');
            out
        }
        FieldType::Select => {
            let s = v.as_str().ok_or_else(|| wrong("a string"))?;
            allowed_value(f, name, s)?;
            s.to_string()
        }
        FieldType::Number => {
            let n = v.as_number().ok_or_else(|| wrong("a number"))?;
            let as_f64 = n.as_f64().unwrap_or(0.0);
            if let Some(min) = f.options.get("min").and_then(Value::as_f64) {
                if as_f64 < min {
                    return Err(bad(format!("{name} must be at least {min}")));
                }
            }
            if let Some(max) = f.options.get("max").and_then(Value::as_f64) {
                if as_f64 > max {
                    return Err(bad(format!("{name} must be at most {max}")));
                }
            }
            if crate::types::option_bool(&f.options, "onlyInt") {
                match n.as_i64() {
                    Some(i) => i.to_string(),
                    None => match n.as_f64() {
                        Some(x) if x.fract() == 0.0 && x.abs() < 9.0e15 => (x as i64).to_string(),
                        _ => return Err(wrong("an integer")),
                    },
                }
            } else {
                n.to_string()
            }
        }
        FieldType::Bool => v
            .as_bool()
            .ok_or_else(|| wrong("true or false"))?
            .to_string(),
        FieldType::Date => {
            let s = v.as_str().ok_or_else(|| wrong("a date string"))?;
            if s.is_empty() && !f.required {
                return Ok(None);
            }
            // ISO-8601 prefixes sort lexicographically, so no date parser is needed.
            let at = |value: &str| value.chars().take(19).collect::<String>();
            if let Some(min) = option_string(f, "min") {
                if at(s) < at(min) {
                    return Err(bad(format!("{name} must be on or after {min}")));
                }
            }
            if let Some(max) = option_string(f, "max") {
                if at(s) > at(max) {
                    return Err(bad(format!("{name} must be on or before {max}")));
                }
            }
            s.to_string()
        }
        FieldType::Relation | FieldType::File => refs(f, v)?,
        FieldType::GeoPoint => geo_point(name, v)?,
        FieldType::Json => {
            let s = v.to_string();
            if let Some(max) = f.options.get("maxSize").and_then(Value::as_u64) {
                if s.len() as u64 > max {
                    return Err(bad(format!("{name} must be at most {max} bytes")));
                }
            }
            s
        }
        _ => return Err(bad(format!("{name} cannot be written"))),
    }))
}

/// A relation's record ids, or a file field's `_files` ids, as one text value.
fn refs(f: &Field, v: &Value) -> Result<String> {
    let name = f.name.as_str();
    if crate::types::is_multiple(&f.options) {
        let items = v
            .as_array()
            .ok_or_else(|| bad(format!("{name} must be a list of ids")))?;
        if f.required && items.is_empty() {
            return Err(bad(format!("{name} is required")));
        }
        let max = f
            .options
            .get("maxSelect")
            .and_then(Value::as_u64)
            .unwrap_or(u64::MAX);
        if items.len() as u64 > max {
            return Err(bad(format!("{name} allows at most {max} ids")));
        }
        let mut out = String::from("{");
        for (i, item) in items.iter().enumerate() {
            let s = item
                .as_str()
                .ok_or_else(|| bad(format!("{name} must be a list of ids")))?;
            if i > 0 {
                out.push(',');
            }
            out.push('"');
            out.push_str(&s.replace('\\', "\\\\").replace('"', "\\\""));
            out.push('"');
        }
        out.push('}');
        Ok(out)
    } else {
        let s = v
            .as_str()
            .ok_or_else(|| bad(format!("{name} must be an id")))?;
        if f.required && s.is_empty() {
            return Err(bad(format!("{name} is required")));
        }
        Ok(s.to_string())
    }
}

/// A GeoJSON point, normalised so two equal points compare equal in filters.
fn geo_point(name: &str, v: &Value) -> Result<String> {
    let wrong = || {
        bad(format!(
            "{name} must be a GeoJSON point like {{\"type\":\"Point\",\"coordinates\":[lon,lat]}}"
        ))
    };
    let point = v.as_object().ok_or_else(wrong)?;
    if point.get("type").and_then(Value::as_str) != Some("Point") {
        return Err(wrong());
    }
    let coords = point
        .get("coordinates")
        .and_then(Value::as_array)
        .ok_or_else(wrong)?;
    let (Some(lon), Some(lat)) = (
        coords.first().and_then(Value::as_f64),
        coords.get(1).and_then(Value::as_f64),
    ) else {
        return Err(wrong());
    };
    if coords.len() != 2 || !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return Err(wrong());
    }
    // The coordinates are kept as sent, so `[1, 2]` does not come back as `[1.0, 2.0]`.
    Ok(json!({"type": "Point", "coordinates": [&coords[0], &coords[1]]}).to_string())
}

/// `image/*` matches `image/png`; anything else is an exact match.
fn mime_listed(pattern: &str, mime: &str) -> bool {
    match pattern.split_once('/') {
        Some((kind, "*")) => mime.starts_with(&format!("{kind}/")),
        _ => pattern.eq_ignore_ascii_case(mime),
    }
}

fn object(body: &Value) -> Result<&Map<String, Value>> {
    body.as_object()
        .ok_or_else(|| bad("the request body must be a JSON object"))
}

/// A relation id must name a live record in the collection its `collectionName`
/// option names; a file name must name a live `_files` row, within `maxSize` and
/// `mimeTypes`, and one that belongs to no other record.
///
/// Files are looked up as the owner: a record may attach a library upload it cannot
/// "see", and the row has to be readable to validate what the record holds.
///
/// shortcut: relation lookups run with the caller's RLS, so a record the caller cannot
/// see counts as missing; switch to an owner-role lookup when relations must cross
/// policies.
async fn check_refs(
    db: &Db,
    c: &Collection,
    given: &[(&Field, &Value)],
    id: Option<&str>,
) -> Result<()> {
    for (f, v) in given {
        if !matches!(f.ty, FieldType::Relation | FieldType::File) {
            continue;
        }
        let name = f.name.as_str();
        let ids: Vec<&str> = match v {
            Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
            Value::String(s) => vec![s.as_str()],
            _ => continue,
        };
        for value in ids.iter().filter(|s| !s.is_empty()) {
            if f.ty == FieldType::File {
                // Records hold the file name, as PocketBase does; the id stays internal.
                let Some(file) = crate::files::by_name(db, value).await? else {
                    return Err(bad(format!("{name}: no file {value:?}")));
                };
                if !file.collection.is_empty()
                    && (file.collection != c.name.as_str() || Some(file.record.as_str()) != id)
                {
                    return Err(bad(format!(
                        "{name}: {value:?} belongs to another record; upload a copy"
                    )));
                }
                let max = f
                    .options
                    .get("maxSize")
                    .and_then(Value::as_u64)
                    .unwrap_or(u64::MAX);
                if file.size as u64 > max {
                    return Err(bad(format!("{name}: {value:?} is larger than {max} bytes")));
                }
                let allowed = option_list(f, "mimeTypes");
                if !allowed.is_empty() && !allowed.iter().any(|p| mime_listed(p, &file.mime_type)) {
                    return Err(bad(format!(
                        "{name}: {} is not an allowed file type",
                        file.mime_type
                    )));
                }
                continue;
            }
            let target = f
                .options
                .get("collectionName")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(format!("{name} has no target collection")))?;
            let table = crate::Ident::new(target)
                .map_err(|_| bad(format!("{name} names a collection that is not valid")))?;
            // As the owner: this proves the id names a record, it does not read
            // one. The caller's rules must not decide where a relation may point,
            // or a target collection without a rule mirror could never be linked.
            let sql = format!("select 1 from {} where \"id\" = $1::text", table.quoted());
            let conn = db.conn().await?;
            let rows = conn.query_typed(&sql, &[typed!(value, TEXT)]).await.pg()?;
            if rows.is_empty() {
                return Err(bad(format!("{name}: no record {value:?} in {target}")));
            }
        }
    }
    Ok(())
}

/// Check the body against the writable fields; unknown keys are an error, so a
/// typo is reported instead of silently dropped.
fn checked<'a>(
    c: &'a Collection,
    body: &'a Map<String, Value>,
    allow_id: bool,
) -> Result<Vec<(&'a Field, &'a Value)>> {
    let fields = writable(c);
    let mut out = Vec::new();
    for (key, value) in body {
        if key == "id" && allow_id {
            continue;
        }
        match fields.iter().find(|f| f.name.as_str() == key) {
            Some(f) => out.push((*f, value)),
            None => return Err(bad(format!("{key:?} is not a field you can set"))),
        }
    }
    Ok(out)
}

/// The shape [`lazypock_core::id::new_id`] makes, so a generated id is always a
/// legal one to send back (an import does exactly that).
fn valid_id(id: &str) -> bool {
    id.len() == 15 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn select_list(c: &Collection, columns: &[&str]) -> String {
    columns
        .iter()
        .map(|col| c.column_sql(col))
        .collect::<Vec<_>>()
        .join(", ")
}

async fn read_back<C: GenericClient + Send + Sync>(
    client: &C,
    c: &Collection,
    id: &str,
) -> Result<Option<Value>> {
    view(client, c, id).await
}

/// The ids a relation field holds: one string, or a list of them.
fn relation_ids(value: &Value) -> Vec<&str> {
    match value {
        Value::String(s) if !s.is_empty() => vec![s.as_str()],
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

/// The records `ids` names, visible columns only, keyed by id. Rows the caller may
/// not read are simply absent: the rules apply to expansion like to any other read.
async fn by_ids<C: GenericClient>(
    client: &C,
    c: &Collection,
    ids: &[String],
    fields: Option<&str>,
) -> Result<std::collections::HashMap<String, Value>> {
    let columns = resolve_fields(c, fields)?;
    let sql = format!(
        "select to_jsonb(t) from (select {} from {} where \"id\" = any($1::text[])) t",
        select_list(c, &columns),
        c.name.quoted()
    );
    let rows = client
        .query_typed(&sql, &[typed!(ids, TEXT_ARRAY)])
        .await
        .pg()?;
    let mut found = std::collections::HashMap::with_capacity(rows.len());
    for row in rows {
        let record: Value = row.get(0);
        if let Some(id) = record.get("id").and_then(Value::as_str) {
            found.insert(id.to_string(), record);
        }
    }
    Ok(found)
}

/// Fill `expand` on every row: one query per relation for the whole page, then the
/// same again inside each related record for what the caller nested under it.
fn expand_items<'a, 'b, C: GenericClient + Send + Sync + 'a>(
    client: &'a C,
    items: &'b mut [Value],
    expand: &'b [Expand],
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'b>>
where
    'a: 'b,
{
    // Boxed because it recurses into the records it just fetched (a nested expand).
    Box::pin(async move {
        if expand.is_empty() {
            return Ok(());
        }
        // A related record is read, so the target's `viewRule` decides — never the
        // action of the request that asked for it (a list must not require `listRule`
        // on the target, and a find must not require anything looser).
        client
            .execute_typed("select set_config('request.action', 'view', true)", &[])
            .await
            .pg()?;
        for e in expand {
            let mut ids: Vec<String> = Vec::new();
            for item in items.iter() {
                if let Some(value) = item.get(&e.field) {
                    for id in relation_ids(value) {
                        if !ids.iter().any(|seen| seen == id) {
                            ids.push(id.to_string());
                        }
                    }
                }
            }
            if ids.is_empty() {
                continue;
            }
            let mut found = by_ids(client, &e.target, &ids, e.fields.as_deref()).await?;
            if !e.children.is_empty() {
                let mut related: Vec<Value> = found.into_values().collect();
                expand_items(client, &mut related, &e.children).await?;
                found = related
                    .into_iter()
                    .filter_map(|r| {
                        let id = r.get("id").and_then(Value::as_str)?.to_string();
                        Some((id, r))
                    })
                    .collect();
            }
            for item in items.iter_mut() {
                let Some(row) = item.as_object_mut() else {
                    continue;
                };
                let Some(value) = row.get(&e.field).cloned() else {
                    continue;
                };
                let picked: Vec<Value> = relation_ids(&value)
                    .into_iter()
                    .filter_map(|id| found.get(id).cloned())
                    .collect();
                let expansion = if e.multiple {
                    Value::Array(picked)
                } else {
                    picked.into_iter().next().unwrap_or(Value::Null)
                };
                let slot = row
                    .entry("expand")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(map) = slot.as_object_mut() {
                    map.insert(e.field.clone(), expansion);
                }
            }
        }
        Ok(())
    })
}

/// One record by id, as whatever role the transaction runs as.
pub async fn view<C: GenericClient + Send + Sync>(
    client: &C,
    c: &Collection,
    id: &str,
) -> Result<Option<Value>> {
    view_with(client, c, id, None, &[]).await
}

/// [`view`] returning only `fields` (see [`ListParams::fields`]) and the `expand`
/// relations the caller named.
pub async fn view_with<C: GenericClient + Send + Sync>(
    client: &C,
    c: &Collection,
    id: &str,
    fields: Option<&str>,
    expand: &[Expand],
) -> Result<Option<Value>> {
    let columns = resolve_fields(c, fields)?;
    let sql = format!(
        "select to_jsonb(t) from (select {} from {} where \"id\" = $1::text) t",
        select_list(c, &columns),
        c.name.quoted()
    );
    let rows = client.query_typed(&sql, &[typed!(id, TEXT)]).await.pg()?;
    let mut record: Option<Value> = rows.first().map(|r| r.get::<_, Value>(0));
    if let Some(record) = record.as_mut() {
        expand_items(client, std::slice::from_mut(record), expand).await?;
    }
    Ok(record)
}

/// Insert. `extra` columns (credentials, prepared by the API) are appended after the
/// validated body. Returns the stored record, read back as the owner.
pub async fn create(
    db: &Db,
    tx: &Transaction<'_>,
    c: &Collection,
    body: &Value,
    extra: &[Extra<'_>],
) -> Result<Value> {
    if c.ty == CollectionType::View {
        return Err(bad("views are read-only"));
    }
    let body = object(body)?;
    let given = checked(c, body, true)?;

    let id = match body.get("id") {
        None => new_id(),
        Some(v) => match v.as_str() {
            Some(s) if valid_id(s) => s.to_string(),
            _ => return Err(bad("id must be 15 letters or digits")),
        },
    };
    check_refs(db, c, &given, Some(&id)).await?;
    for f in writable(c) {
        let supplied = body.get(f.name.as_str()).is_some_and(|v| !v.is_null());
        if f.required && !supplied {
            return Err(bad(format!("{} is required", f.name)));
        }
    }

    let mut cols = vec!["\"id\"".to_string()];
    let mut marks = vec!["$1::text".to_string()];
    let mut params: Vec<Option<String>> = vec![Some(id.clone())];
    for (f, v) in given {
        cols.push(f.name.quoted());
        push_value(&mut marks, &mut params, field_text(f, v)?, cast_for(f));
    }
    for f in writable(c) {
        let Some(pattern) = option_string(f, "autogeneratePattern") else {
            continue;
        };
        if body.get(f.name.as_str()).is_some_and(|v| !v.is_null()) {
            continue;
        }
        cols.push(f.name.quoted());
        push_value(
            &mut marks,
            &mut params,
            Some(generate(pattern)),
            cast_for(f),
        );
    }
    for (name, value) in extra {
        cols.push(format!("\"{}\"", name.replace('"', "")));
        push_value(&mut marks, &mut params, Some((*value).to_string()), "text");
    }

    let sql = format!(
        "insert into {} ({}) values ({})",
        c.name.quoted(),
        cols.join(", "),
        marks.join(", ")
    );
    run(tx, &sql, &params).await?;

    rls::assume_owner(tx).await?;
    let record = read_back(tx, c, &id).await?.ok_or_else(|| {
        lazypock_core::Error::Internal("the record was written but could not be read back".into())
    })?;
    crate::files::adopt(tx, c, &id, &record).await?;
    Ok(record)
}

/// Update the given fields. `None` when no such record is visible to the caller.
pub async fn update(
    db: &Db,
    tx: &Transaction<'_>,
    c: &Collection,
    id: &str,
    body: &Value,
    extra: &[Extra<'_>],
) -> Result<Option<Value>> {
    if c.ty == CollectionType::View {
        return Err(bad("views are read-only"));
    }
    let given = checked(c, object(body)?, false)?;
    check_refs(db, c, &given, Some(id)).await?;

    let mut sets = vec!["\"updated\" = now()".to_string()];
    let mut marks = vec!["$1::text".to_string()];
    let mut params: Vec<Option<String>> = vec![Some(id.to_string())];
    for (f, v) in given {
        let text = field_text(f, v)?;
        sets.push(format!(
            "{} = {}",
            f.name.quoted(),
            placeholder(&mut marks, &mut params, text, cast_for(f))
        ));
    }
    for (name, value) in extra {
        sets.push(format!(
            "\"{}\" = {}",
            name.replace('"', ""),
            placeholder(&mut marks, &mut params, Some((*value).to_string()), "text")
        ));
    }

    let sql = format!(
        "update {} set {} where \"id\" = $1::text returning \"id\"",
        c.name.quoted(),
        sets.join(", ")
    );
    if run(tx, &sql, &params).await?.is_empty() {
        return Ok(None);
    }
    rls::assume_owner(tx).await?;
    let record = read_back(tx, c, id).await?;
    if let Some(record) = &record {
        crate::files::adopt(tx, c, id, record).await?;
    }
    Ok(record)
}

/// Delete. `false` when no such record is visible to the caller. The files the
/// record owned go with it, so nothing is left orphaned in the library.
pub async fn delete(tx: &Transaction<'_>, c: &Collection, id: &str) -> Result<bool> {
    if c.ty == CollectionType::View {
        return Err(bad("views are read-only"));
    }
    let sql = format!(
        "delete from {} where \"id\" = $1::text returning \"id\"",
        c.name.quoted()
    );
    if run(tx, &sql, &[Some(id.to_string())]).await?.is_empty() {
        return Ok(false);
    }
    rls::assume_owner(tx).await?;
    crate::files::release(tx, c, id).await?;
    Ok(true)
}

fn push_value(
    marks: &mut Vec<String>,
    params: &mut Vec<Option<String>>,
    value: Option<String>,
    cast: &str,
) {
    let m = placeholder(marks, params, value, cast);
    marks.push(m);
}

/// A `$n::text::cast` (or `NULL`) expression for `value`; the parameter is recorded.
fn placeholder(
    _marks: &mut Vec<String>,
    params: &mut Vec<Option<String>>,
    value: Option<String>,
    cast: &str,
) -> String {
    match value {
        None => "NULL".to_string(),
        Some(v) => {
            params.push(Some(v));
            if cast == "text" {
                format!("${}::text", params.len())
            } else {
                format!("${}::text::{cast}", params.len())
            }
        }
    }
}

async fn run(
    tx: &Transaction<'_>,
    sql: &str,
    params: &[Option<String>],
) -> Result<Vec<tokio_postgres::Row>> {
    use tokio_postgres::types::{ToSql, Type};
    let typed: Vec<(&(dyn ToSql + Sync), Type)> = params
        .iter()
        .map(|p| (p as &(dyn ToSql + Sync), Type::TEXT))
        .collect();
    tx.query_typed(sql, &typed).await.map_err(error::pg_error)
}

// ---- begin/run/commit wrappers ---------------------------------------------------

/// begin (role + action) / run / commit, rolling back on error.
macro_rules! in_tx {
    ($db:expr, $ctx:expr, $action:expr, |$tx:ident| $body:expr) => {{
        let mut conn = $db.conn().await?;
        let $tx = rls::begin(&mut conn, &$ctx.clone().with_action($action)).await?;
        match $body.await {
            Ok(v) => {
                $tx.commit().await.pg()?;
                Ok(v)
            }
            Err(e) => {
                let _ = $tx.rollback().await;
                Err(e)
            }
        }
    }};
}

pub async fn view_as(
    db: &Db,
    c: &Collection,
    ctx: &RequestContext,
    id: &str,
    expand: &[Expand],
) -> Result<Option<Value>> {
    let c = for_owner(c, ctx);
    in_tx!(db, ctx, Action::View, |tx| view_with(
        &tx,
        c.as_ref(),
        id,
        None,
        expand
    ))
}

/// [`view_as`] returning only `fields`.
pub async fn view_select_as(
    db: &Db,
    c: &Collection,
    ctx: &RequestContext,
    id: &str,
    fields: Option<&str>,
    expand: &[Expand],
) -> Result<Option<Value>> {
    let c = for_owner(c, ctx);
    in_tx!(db, ctx, Action::View, |tx| view_with(
        &tx,
        c.as_ref(),
        id,
        fields,
        expand
    ))
}

pub async fn create_as(
    db: &Db,
    c: &Collection,
    ctx: &RequestContext,
    body: &Value,
    extra: &[Extra<'_>],
) -> Result<Value> {
    let c = for_owner(c, ctx);
    in_tx!(db, ctx, Action::Write, |tx| create(
        db,
        &tx,
        c.as_ref(),
        body,
        extra
    ))
}

pub async fn update_as(
    db: &Db,
    c: &Collection,
    ctx: &RequestContext,
    id: &str,
    body: &Value,
    extra: &[Extra<'_>],
) -> Result<Option<Value>> {
    let c = for_owner(c, ctx);
    in_tx!(db, ctx, Action::Update, |tx| update(
        db,
        &tx,
        c.as_ref(),
        id,
        body,
        extra
    ))
}

pub async fn delete_as(db: &Db, c: &Collection, ctx: &RequestContext, id: &str) -> Result<bool> {
    in_tx!(db, ctx, Action::Delete, |tx| delete(&tx, c, id))
}

#[cfg(test)]
mod write_tests {
    use super::*;
    use crate::types::CollectionType;

    fn field(name: &str, ty: FieldType, required: bool, options: Value) -> Field {
        let mut f = Field::new(name, ty).unwrap();
        f.required = required;
        f.options = options;
        f
    }

    fn coll() -> Collection {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        c.fields = vec![
            field("title", FieldType::Text, true, json!({})),
            field("views", FieldType::Number, false, json!({"onlyInt": true})),
            field("score", FieldType::Number, false, json!({})),
            field("mail", FieldType::Email, false, json!({})),
            field("site", FieldType::Url, false, json!({})),
            field(
                "kind",
                FieldType::Select,
                false,
                json!({"values": ["a", "b"]}),
            ),
            field("code", FieldType::Text, false, json!({"min": 2, "max": 4})),
            field(
                "tag",
                FieldType::Text,
                false,
                json!({"pattern": "^[a-z]+$"}),
            ),
            field(
                "home",
                FieldType::Url,
                false,
                json!({"onlyDomains": ["example.com"]}),
            ),
            field(
                "nums",
                FieldType::Number,
                false,
                json!({"min": 1, "max": 9}),
            ),
            field("blob", FieldType::Json, false, json!({"maxSize": 20})),
            field(
                "when",
                FieldType::Date,
                false,
                json!({"min": "2024-01-01", "max": "2024-12-31"}),
            ),
            field(
                "many",
                FieldType::Select,
                false,
                json!({"values": ["a", "b"], "maxSelect": 2}),
            ),
            field("meta", FieldType::Json, false, json!({})),
            field("ok", FieldType::Bool, false, json!({})),
        ];
        c
    }

    fn text(name: &str, v: Value) -> Result<Option<String>> {
        let c = coll();
        let f = c.fields.iter().find(|f| f.name.as_str() == name).unwrap();
        field_text(f, &v)
    }

    #[test]
    fn values_are_converted_and_checked() {
        assert_eq!(text("title", json!("hi")).unwrap().as_deref(), Some("hi"));
        assert!(
            text("title", json!("")).is_err(),
            "required text must be non-empty"
        );
        assert!(text("title", json!(null)).is_err());
        assert!(text("title", json!(5)).is_err());
        assert_eq!(text("views", json!(7)).unwrap().as_deref(), Some("7"));
        assert_eq!(text("views", json!(7.0)).unwrap().as_deref(), Some("7"));
        assert_eq!(text("code", json!("abc")).unwrap().as_deref(), Some("abc"));
        assert!(text("code", json!("a")).is_err(), "below min");
        assert!(text("code", json!("abcde")).is_err(), "above max");
        assert!(text("tag", json!("abc")).is_ok());
        assert!(text("tag", json!("aBc")).is_err(), "pattern must match");
        assert!(text("home", json!("https://example.com/x")).is_ok());
        assert!(text("home", json!("https://evil.test/x")).is_err());
        assert!(text("nums", json!(5)).is_ok());
        assert!(text("nums", json!(0)).is_err());
        assert!(text("nums", json!(10)).is_err());
        assert!(text("blob", json!({"a": 1})).is_ok());
        assert!(text("blob", json!({"a": "0123456789012345"})).is_err());
        assert!(text("when", json!("2024-06-01T00:00:00Z")).is_ok());
        assert!(text("when", json!("2023-06-01T00:00:00Z")).is_err());
        assert!(text("when", json!("2025-06-01T00:00:00Z")).is_err());
        assert!(text("many", json!(["a", "b"])).is_ok());
        assert!(text("many", json!(["a", "b", "a"])).is_err(), "maxSelect");
        assert_eq!(generate("[a-z]{4}").len(), 4);
        assert!(generate("[a-z]{4}").chars().all(|c| c.is_ascii_lowercase()));
        assert_eq!(generate("tag-[0-9]{3}").len(), 7);
        assert!(text("views", json!(7.5)).is_err());
        assert!(text("views", json!("7")).is_err());
        assert_eq!(text("score", json!(1.5)).unwrap().as_deref(), Some("1.5"));
        assert_eq!(
            text("mail", json!(" a@b.co ")).unwrap().as_deref(),
            Some("a@b.co")
        );
        assert!(text("mail", json!("nope")).is_err());
        assert_eq!(
            text("mail", json!("")).unwrap(),
            None,
            "empty optional email is null"
        );
        assert!(text("site", json!("https://x.io/p")).is_ok());
        assert!(text("site", json!("ftp://x.io")).is_err());
        assert!(text("site", json!("javascript:alert(1)")).is_err());
        assert!(text("kind", json!("a")).is_ok());
        assert!(text("kind", json!("z")).is_err());
        assert_eq!(
            text("meta", json!({"a": [1, 2]})).unwrap().as_deref(),
            Some(r#"{"a":[1,2]}"#)
        );
        assert_eq!(text("ok", json!(true)).unwrap().as_deref(), Some("true"));
        assert!(text("ok", json!("true")).is_err());
        assert_eq!(text("views", json!(null)).unwrap(), None);
    }

    #[test]
    fn relation_file_and_point_values_are_converted() {
        let with = |ty, options| {
            let mut f = Field::new("x", ty).unwrap();
            f.options = options;
            f
        };
        let rel = with(FieldType::Relation, json!({"collectionName": "users"}));
        assert_eq!(refs(&rel, &json!("abc")).unwrap(), "abc");
        assert!(refs(&rel, &json!(5)).is_err(), "ids are strings");
        let mut rel = rel;
        rel.required = true;
        assert!(refs(&rel, &json!("")).is_err(), "required means non-empty");
        let many = with(
            FieldType::Relation,
            json!({"collectionName": "users", "maxSelect": 2}),
        );
        assert_eq!(refs(&many, &json!(["a", "b"])).unwrap(), r#"{"a","b"}"#);
        assert!(refs(&many, &json!(["a", "b", "c"])).is_err(), "maxSelect");
        let file = with(FieldType::File, json!({"maxSelect": 2}));
        assert_eq!(refs(&file, &json!(["x.webp"])).unwrap(), r#"{"x.webp"}"#);

        let point = |v: Value| serde_json::from_str::<Value>(&geo_point("p", &v).unwrap()).unwrap();
        assert_eq!(
            point(json!({"type": "Point", "coordinates": [1.5, -2]})),
            json!({"type": "Point", "coordinates": [1.5, -2]})
        );
        assert!(geo_point("p", &json!({"type": "LineString", "coordinates": [0, 0]})).is_err());
        assert!(geo_point("p", &json!({"type": "Point", "coordinates": [200, 0]})).is_err());
        assert!(geo_point("p", &json!({"type": "Point", "coordinates": [1, 2, 3]})).is_err());
        assert!(geo_point("p", &json!([1, 2])).is_err());

        assert!(mime_listed("image/*", "image/png"));
        assert!(mime_listed("application/pdf", "application/pdf"));
        assert!(!mime_listed("image/*", "text/plain"));
        assert!(!mime_listed("application/pdf", "image/png"));
    }

    #[test]
    fn only_writable_known_fields_are_accepted() {
        let c = coll();
        let ok = json!({"title": "t", "views": 1});
        assert_eq!(checked(&c, ok.as_object().unwrap(), true).unwrap().len(), 2);
        for bad in [
            json!({"nope": 1}),
            json!({"created": "x"}),
            json!({"updated": "x"}),
            json!({"password_hash": "x"}),
        ] {
            assert!(
                checked(&c, bad.as_object().unwrap(), true).is_err(),
                "{bad}"
            );
        }
        assert!(
            checked(&c, json!({"id": "abc"}).as_object().unwrap(), true).is_ok(),
            "id allowed on create"
        );
        assert!(
            checked(&c, json!({"id": "abc"}).as_object().unwrap(), false).is_err(),
            "not on update"
        );
        // auth collections: credentials and hidden fields are never writable
        let mut auth = Collection::new("users", CollectionType::Auth).unwrap();
        auth.fields = crate::schema::auth_system_fields();
        let names: Vec<&str> = writable(&auth).iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["email", "emailVisibility"]);
    }

    #[test]
    fn ids_and_placeholders() {
        assert!(
            valid_id("abcde12345fghij")
                && valid_id("ABCDE12345FGHIJ")
                && !valid_id("short")
                && !valid_id("abcde12345fghi!")
        );
        let (mut marks, mut params) = (vec![], vec![Some("id".to_string())]);
        assert_eq!(
            placeholder(&mut marks, &mut params, Some("7".into()), "bigint"),
            "$2::text::bigint"
        );
        assert_eq!(placeholder(&mut marks, &mut params, None, "bigint"), "NULL");
        assert_eq!(
            placeholder(&mut marks, &mut params, Some("x".into()), "text"),
            "$3::text"
        );
        assert_eq!(params.len(), 3, "NULL takes no parameter");
    }
}
