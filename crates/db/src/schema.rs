//! The model of a collection (as stored in `_collections` / `_fields`) and the
//! in-memory snapshot of all of them.
//!
//! Readers use [`SchemaCache`]: a lock-free `Arc` swap, so a request never waits
//! for a reload and never touches the database to learn a collection's shape.

use crate::error::{self, PgExt};
use crate::ident::Ident;
use crate::types::{CollectionType, FieldType, Kind, is_multiple};
use arc_swap::ArcSwap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio_postgres::GenericClient;

use lazypock_core::Result;

pub const MAX_FIELDS: usize = 100;
/// Columns every collection table has.
pub const SYSTEM_FIELDS: [&str; 3] = ["id", "created", "updated"];
/// Columns an auth collection has on top (see migration 0006 for the field twin).
pub const AUTH_COLUMNS: [&str; 5] = [
    "email",
    "password_hash",
    "verified",
    "token_key",
    "emailVisibility",
];
/// SQL that yields an auth record's `email` only to those allowed to see it: the owner
/// (a superuser's role is not one of the two request roles), the account itself, or
/// anybody when the account set `emailVisibility`. Everyone else gets NULL.
///
/// It is used wherever a client can *see* or *probe* the column: the select list, and
/// filters/sorts (so `?filter=email='x@y.z'` cannot be used to find out whether an
/// address is registered). Row-level-security rules are trusted and use the raw column.
pub(crate) const MASKED_EMAIL_SQL: &str = "(case when \"emailVisibility\" or \"id\" = auth.uid()::text or current_user not in ('lazypock_anon', 'lazypock_authenticated') then \"email\" end)";

/// Credentials that must never be returned to a client.
pub const CREDENTIAL_COLUMNS: [&str; 2] = ["password_hash", "token_key"];

fn empty_object() -> Value {
    json!({})
}

fn base() -> CollectionType {
    CollectionType::Base
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    #[serde(default)]
    pub id: String,
    pub name: Ident,
    #[serde(rename = "type")]
    pub ty: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default, rename = "unique")]
    pub is_unique: bool,
    #[serde(default = "empty_object")]
    pub options: Value,
    #[serde(default)]
    pub position: i32,
}

impl Field {
    pub fn new(name: &str, ty: FieldType) -> Result<Self> {
        Ok(Field {
            id: String::new(),
            name: Ident::new(name)?,
            ty,
            required: false,
            is_unique: false,
            options: empty_object(),
            position: 0,
        })
    }

    /// Hidden fields never appear in responses or in filters/sorts.
    pub fn hidden(&self) -> bool {
        self.ty == FieldType::Password
            || self
                .options
                .get("hidden")
                .and_then(Value::as_bool)
                .unwrap_or(false)
    }

    pub fn kind(&self) -> Option<Kind> {
        self.ty.kind(&self.options)
    }

    /// The field as the Studio sees it: the stored shape plus the output-only flags.
    pub fn to_admin_json(&self, system: bool) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_else(|_| json!({}));
        v["system"] = Value::Bool(system);
        v["hidden"] = Value::Bool(self.hidden());
        v
    }
}

/// `id`, `created` and `updated`: every collection table has them. They are not rows in
/// `_fields`, so they are described here. `created`/`updated` are `autodate` fields.
fn builtin_fields() -> Vec<Value> {
    let f = |name: &str, ty: &str, unique: bool, options: Value, position: i32| {
        json!({
            "id": format!("system_{name}"), "name": name, "type": ty,
            "required": true, "unique": unique, "options": options, "position": position,
            "system": true, "hidden": false,
        })
    };
    vec![
        f("id", "text", true, json!({"primaryKey": true}), -3),
        f(
            "created",
            "autodate",
            false,
            json!({"onCreate": true, "onUpdate": false}),
            -2,
        ),
        f(
            "updated",
            "autodate",
            false,
            json!({"onCreate": true, "onUpdate": true}),
            -1,
        ),
    ]
}

/// Accept what the Studio sends back after fetching a collection (`to_admin_json`):
/// the output-only `system` flag is dropped, fields marked `system` (the built-ins and an
/// auth collection's own) are ignored because the engine provides them, and a top-level
/// `hidden` is stored where the engine keeps it, in `options.hidden`.
pub fn normalize_collection_input(v: &mut Value) -> Result<()> {
    if let Some(fields) = v.get_mut("fields").and_then(Value::as_array_mut) {
        fields.retain(|f| !f.get("system").and_then(Value::as_bool).unwrap_or(false));
        for f in fields.iter_mut() {
            normalize_field_input(f)?;
        }
    }
    Ok(())
}

/// One field: `hidden` moves into `options.hidden`, `system` is dropped.
pub fn normalize_field_input(f: &mut Value) -> Result<()> {
    let Some(obj) = f.as_object_mut() else {
        return Ok(());
    };
    obj.remove("system");
    if let Some(hidden) = obj.remove("hidden") {
        let hidden = hidden
            .as_bool()
            .ok_or_else(|| error::invalid_schema("hidden must be true or false"))?;
        let options = obj.entry("options").or_insert_with(empty_object);
        match options.as_object_mut() {
            Some(m) => {
                m.insert("hidden".into(), Value::Bool(hidden));
            }
            None => return Err(error::invalid_schema("options must be an object")),
        }
    }
    Ok(())
}

/// Access rules. `None` = locked, `Some("")` = public, `Some(expr)` = filter.
/// Keys are camelCase in storage (`listRule`, ...); unknown keys are preserved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rules {
    #[serde(default)]
    pub list_rule: Option<String>,
    #[serde(default)]
    pub view_rule: Option<String>,
    #[serde(default)]
    pub create_rule: Option<String>,
    #[serde(default)]
    pub update_rule: Option<String>,
    #[serde(default)]
    pub delete_rule: Option<String>,
    #[serde(default)]
    pub manage_rule: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    #[serde(default)]
    pub id: String,
    pub name: Ident,
    #[serde(rename = "type", default = "base")]
    pub ty: CollectionType,
    #[serde(default = "empty_object")]
    pub options: Value,
    #[serde(default)]
    pub rules: Rules,
    #[serde(default)]
    pub fields: Vec<Field>,
    /// The plugin manifest that owns this collection, if it was created by one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

impl Collection {
    pub fn new(name: &str, ty: CollectionType) -> Result<Self> {
        Ok(Collection {
            id: String::new(),
            name: Ident::new(name)?,
            ty,
            options: empty_object(),
            rules: Rules::default(),
            fields: Vec::new(),
            plugin_id: None,
        })
    }

    /// An option flag in `options`: written `false` to turn a feature off, absent
    /// (the default) means on.
    fn option_flag(&self, key: &str) -> bool {
        self.options
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// Whether a password-setting create is allowed over HTTP (a sign-up).
    pub fn allow_signup(&self) -> bool {
        self.option_flag("allowSignup")
    }

    /// Whether the password-reset endpoints work at all.
    pub fn allow_password_reset(&self) -> bool {
        self.option_flag("allowPasswordReset")
    }

    /// Whether writes to this collection emit realtime events.
    pub fn realtime_enabled(&self) -> bool {
        self.option_flag("realtime")
    }

    /// Structural checks, then a dry-run compile of every rule so a bad rule is
    /// rejected when it is saved, not when the first request hits it.
    pub fn validate(&self) -> Result<()> {
        if self.ty == CollectionType::View {
            return Err(error::invalid_schema(
                "view collections are not supported yet",
            ));
        }
        if self.fields.len() > MAX_FIELDS {
            return Err(error::invalid_schema(format!(
                "at most {MAX_FIELDS} fields"
            )));
        }
        let mut seen = HashSet::new();
        for f in &self.fields {
            let name = f.name.as_str();
            let reserved = SYSTEM_FIELDS.contains(&name)
                || (self.ty.is_auth() && AUTH_COLUMNS.contains(&name));
            if reserved {
                return Err(error::invalid_schema(format!("{name:?} is a system field")));
            }
            if !seen.insert(name) {
                return Err(error::invalid_schema(format!("duplicate field {name:?}")));
            }
            f.ty.column_type(&f.options)?;
            if f.ty == FieldType::Relation {
                let target = f.options.get("collectionName").and_then(Value::as_str);
                match target.map(Ident::new) {
                    Some(Ok(_)) => {}
                    Some(Err(_)) => {
                        return Err(error::invalid_schema(format!(
                            "{name:?} names an invalid collection"
                        )));
                    }
                    None => {
                        return Err(error::invalid_schema(format!(
                            "{name:?} needs a `collectionName` option"
                        )));
                    }
                }
            }
            if f.ty == FieldType::Password {
                return Err(error::invalid_schema(
                    "password fields are reserved for auth collections",
                ));
            }
            if f.options.get("default").is_some_and(|d| !d.is_null()) {
                return Err(error::invalid_schema(
                    "the `default` option is not supported yet",
                ));
            }
        }
        crate::rls::validate_rules(self)
    }

    /// How a filter/sort may use a column; `None` for anything unknown or hidden.
    pub fn column_kind(&self, name: &str) -> Option<Kind> {
        match name {
            "id" => Some(Kind::Text),
            "created" | "updated" => Some(Kind::Date),
            _ => self
                .fields
                .iter()
                .find(|f| f.name.as_str() == name && !f.hidden())
                .and_then(Field::kind),
        }
    }

    /// `user.email` → the relations to follow and the column at the end (the last name
    /// in the path). `Err` is the reason, so a filter and a sort can word it their way.
    pub fn relation_path(
        &self,
        schema: &Schema,
        path: &str,
    ) -> std::result::Result<(Vec<RelationStep>, String), String> {
        let segs: Vec<&str> = path.split('.').collect();
        if segs.len() - 1 > MAX_PATH_DEPTH {
            return Err(format!("at most {MAX_PATH_DEPTH} relations deep"));
        }
        let mut steps: Vec<RelationStep> = Vec::new();
        for (i, seg) in segs.iter().enumerate().take(segs.len() - 1) {
            let scope = match steps.last() {
                Some(step) => step.target.as_ref(),
                None => self,
            };
            let so_far = segs[..=i].join(".");
            let rel = scope
                .fields
                .iter()
                .find(|f| f.name.as_str() == *seg && !f.hidden() && f.ty == FieldType::Relation)
                .ok_or_else(|| format!("unknown relation {so_far:?}"))?;
            let target = rel
                .options
                .get("collectionName")
                .and_then(|v| v.as_str())
                .and_then(|n| schema.get(n))
                .ok_or_else(|| format!("relation {so_far:?} has no target collection"))?;
            steps.push(RelationStep {
                field: rel.name.clone(),
                multiple: is_multiple(&rel.options),
                target: target.clone(),
            });
        }
        Ok((steps, segs[segs.len() - 1].to_string()))
    }

    /// The collection a path's last segment belongs to (`self` for a plain column).
    pub fn path_leaf<'a>(&'a self, steps: &'a [RelationStep]) -> &'a Collection {
        match steps.last() {
            Some(step) => step.target.as_ref(),
            None => self,
        }
    }

    /// The administrative view of this collection, for the Studio (superusers only).
    ///
    /// `fields` is the whole table as a superuser needs to see it: the built-in `id`,
    /// `created` and `updated` first, then the stored fields, **including hidden ones**.
    /// Two computed flags tell them apart (they are output-only, nothing stores them):
    /// `system` (built in, or an auth collection's own `email`, `password_hash`, ...: not
    /// editable) and `hidden` (never returned by the records API).
    pub fn to_admin_json(&self) -> Value {
        let mut out = serde_json::to_value(self).unwrap_or_else(|_| json!({}));
        let mut fields: Vec<Value> = builtin_fields();
        fields.extend(
            self.fields
                .iter()
                .map(|f| f.to_admin_json(self.is_system_field(f.name.as_str()))),
        );
        out["fields"] = Value::Array(fields);
        out
    }

    /// Built in, or one of an auth collection's own columns.
    pub fn is_system_field(&self, name: &str) -> bool {
        SYSTEM_FIELDS.contains(&name) || (self.ty.is_auth() && AUTH_COLUMNS.contains(&name))
    }

    /// The select-list expression for one visible column.
    pub(crate) fn column_sql(&self, col: &str) -> String {
        if self.ty.is_auth() && col == "email" {
            format!("{MASKED_EMAIL_SQL} as \"email\"")
        } else {
            format!("\"{col}\"")
        }
    }

    /// Columns a response may include, in order. Credentials are never among
    /// them: `password_hash` is a hidden field and `token_key` is not a field.
    pub fn visible_columns(&self) -> Vec<&str> {
        let mut cols = vec!["id", "created", "updated"];
        cols.extend(
            self.fields
                .iter()
                .filter(|f| !f.hidden() && !CREDENTIAL_COLUMNS.contains(&f.name.as_str()))
                .map(|f| f.name.as_str()),
        );
        cols
    }
}

/// The fields an auth collection has whether or not anybody declared them
/// (the Rust twin of migration 0006).
pub(crate) fn auth_system_fields() -> Vec<Field> {
    let f = |name: &str, ty, required, is_unique, options: Value, position| Field {
        id: lazypock_core::id::new_id(),
        name: Ident::new(name).expect("static name"),
        ty,
        required,
        is_unique,
        options,
        position,
    };
    vec![
        f("email", FieldType::Email, true, true, json!({}), 1),
        f(
            "password_hash",
            FieldType::Password,
            false,
            false,
            json!({"hidden": true, "writeOnly": true}),
            2,
        ),
        f(
            "verified",
            FieldType::Bool,
            false,
            false,
            json!({"hidden": true}),
            3,
        ),
        f(
            "emailVisibility",
            FieldType::Bool,
            false,
            false,
            json!({}),
            4,
        ),
    ]
}

// ---- loading ---------------------------------------------------------------

/// Read every collection with its fields. A row that cannot be understood (a
/// name that fails validation, an unknown type) is skipped with a warning, so
/// one bad row never takes the whole schema down.
pub async fn load_all<C: GenericClient>(client: &C) -> Result<Vec<Collection>> {
    let rows = client
        .query_typed(
            "select c.id, c.name, c.type, c.options, c.rules, c.plugin_id, \
                    f.id, f.name, f.type, f.required, f.is_unique, f.options, f.position \
             from _collections c left join _fields f on f.collection_id = c.id \
             order by c.name, f.position, f.name",
            &[],
        )
        .await
        .pg()?;

    let mut out: Vec<Collection> = Vec::new();
    let mut current: Option<Collection> = None;
    let mut skip_id = String::new();

    for row in rows {
        let cid: String = row.get(0);
        if cid == skip_id {
            continue;
        }
        if current.as_ref().map(|c| c.id.as_str()) != Some(cid.as_str()) {
            out.extend(current.take());
            match collection_header(&row) {
                Ok(c) => current = Some(c),
                Err(e) => {
                    tracing::warn!(collection = %row.get::<_, String>(1), error = %e, "skipping a collection that cannot be loaded");
                    skip_id = cid;
                    continue;
                }
            }
        }
        if row.get::<_, Option<String>>(6).is_none() {
            continue;
        }
        match field_from_row(&row) {
            Ok(f) => current.as_mut().expect("set above").fields.push(f),
            Err(e) => {
                tracing::warn!(collection = %row.get::<_, String>(1), error = %e, "skipping a field that cannot be loaded")
            }
        }
    }
    out.extend(current);
    Ok(out)
}

fn collection_header(row: &tokio_postgres::Row) -> Result<Collection> {
    let rules: Value = row.get(4);
    Ok(Collection {
        id: row.get(0),
        name: Ident::new(row.get::<_, String>(1))?,
        ty: CollectionType::parse(&row.get::<_, String>(2))?,
        options: row.get(3),
        rules: serde_json::from_value(rules)
            .map_err(|e| error::invalid_schema(format!("rules: {e}")))?,
        fields: Vec::new(),
        plugin_id: row.get(5),
    })
}

fn field_from_row(row: &tokio_postgres::Row) -> Result<Field> {
    Ok(Field {
        id: row.get(6),
        name: Ident::new(row.get::<_, String>(7))?,
        ty: FieldType::parse(&row.get::<_, String>(8))?,
        required: row.get::<_, Option<bool>>(9).unwrap_or(false),
        is_unique: row.get::<_, Option<bool>>(10).unwrap_or(false),
        options: row.get::<_, Option<Value>>(11).unwrap_or_else(empty_object),
        position: row.get::<_, Option<i32>>(12).unwrap_or(0),
    })
}

// ---- snapshot --------------------------------------------------------------

/// How deep a dotted field path may go (`a.b.c.d`).
const MAX_PATH_DEPTH: usize = 4;

/// One hop of a `relation.column` path: a relation field and the collection its ids name.
#[derive(Clone, Debug)]
pub struct RelationStep {
    pub field: Ident,
    pub multiple: bool,
    pub target: Arc<Collection>,
}

#[derive(Debug, Default)]
pub struct Schema {
    by_name: HashMap<String, Arc<Collection>>,
}

impl Schema {
    /// A fixed snapshot, for tests.
    #[cfg(test)]
    pub(crate) fn of(cols: Vec<Collection>) -> Self {
        Schema {
            by_name: cols
                .into_iter()
                .map(|c| (c.name.to_string(), Arc::new(c)))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Arc<Collection>> {
        self.by_name.get(name)
    }
    pub fn get_by_id(&self, id: &str) -> Option<&Arc<Collection>> {
        self.by_name.values().find(|c| c.id == id)
    }
    pub fn len(&self) -> usize {
        self.by_name.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Collection>> {
        self.by_name.values()
    }
}

#[derive(Debug)]
pub struct SchemaCache(ArcSwap<Schema>);

impl Default for SchemaCache {
    fn default() -> Self {
        SchemaCache(ArcSwap::from_pointee(Schema::default()))
    }
}

impl SchemaCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The current snapshot. Cheap; hold it for the duration of one request.
    pub fn snapshot(&self) -> Arc<Schema> {
        self.0.load_full()
    }

    pub fn get(&self, name: &str) -> Option<Arc<Collection>> {
        self.0.load().get(name).cloned()
    }

    pub fn len(&self) -> usize {
        self.0.load().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Rebuild the snapshot from the database. On error the previous snapshot is
    /// kept (the caller decides whether that is fatal).
    pub async fn reload<C: GenericClient>(&self, client: &C) -> Result<Arc<Schema>> {
        let by_name = load_all(client)
            .await?
            .into_iter()
            .map(|c| (c.name.as_str().to_owned(), Arc::new(c)))
            .collect();
        let schema = Arc::new(Schema { by_name });
        self.0.store(schema.clone());
        Ok(schema)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coll(fields: Vec<Field>) -> Collection {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        c.fields = fields;
        c
    }

    #[test]
    fn rejects_system_duplicate_and_unsupported_fields() {
        assert!(
            coll(vec![Field::new("id", FieldType::Text).unwrap()])
                .validate()
                .is_err()
        );
        assert!(
            coll(vec![
                Field::new("a", FieldType::Text).unwrap(),
                Field::new("a", FieldType::Bool).unwrap()
            ])
            .validate()
            .is_err()
        );
        assert!(
            coll(vec![Field::new("r", FieldType::Relation).unwrap()])
                .validate()
                .is_err()
        );
        assert!(
            coll(vec![Field::new("p", FieldType::Password).unwrap()])
                .validate()
                .is_err()
        );
        assert!(
            coll(vec![Field::new("title", FieldType::Text).unwrap()])
                .validate()
                .is_ok()
        );
        let mut auth = Collection::new("users", CollectionType::Auth).unwrap();
        auth.fields = vec![Field::new("email", FieldType::Text).unwrap()];
        assert!(
            auth.validate().is_err(),
            "auth system column names are reserved"
        );
        let mut v = Collection::new("v", CollectionType::View).unwrap();
        v.fields = vec![];
        assert!(v.validate().is_err());
    }

    #[test]
    fn hidden_fields_are_neither_visible_nor_filterable() {
        let mut c = Collection::new("users", CollectionType::Auth).unwrap();
        c.fields = auth_system_fields();
        assert_eq!(c.column_kind("email"), Some(Kind::Text));
        assert_eq!(c.column_kind("password_hash"), None);
        assert_eq!(c.column_kind("token_key"), None);
        assert_eq!(c.column_kind("verified"), None, "hidden");
        let cols = c.visible_columns();
        assert!(cols.contains(&"email") && cols.contains(&"emailVisibility"));
        assert!(
            !cols.contains(&"password_hash")
                && !cols.contains(&"token_key")
                && !cols.contains(&"verified")
        );
    }

    fn names(v: &Value) -> Vec<String> {
        v["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn the_admin_view_lists_every_field_with_flags() {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        let mut secret = Field::new("note", FieldType::Text).unwrap();
        secret.options = json!({"hidden": true});
        c.fields = vec![Field::new("title", FieldType::Text).unwrap(), secret];
        let v = c.to_admin_json();
        assert_eq!(names(&v), ["id", "created", "updated", "title", "note"]);
        let flag = |name: &str, key: &str| {
            v["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["name"] == name)
                .unwrap()[key]
                .as_bool()
                .unwrap()
        };
        for sys in ["id", "created", "updated"] {
            assert!(flag(sys, "system") && !flag(sys, "hidden"), "{sys}");
        }
        assert!(!flag("title", "system") && !flag("title", "hidden"));
        assert!(
            !flag("note", "system") && flag("note", "hidden"),
            "a hidden user field is listed, flagged hidden, not system"
        );
        assert_eq!(v["fields"][1]["type"], "autodate");
        // what a client is allowed to see is a different matter
        assert_eq!(c.visible_columns(), ["id", "created", "updated", "title"]);
    }

    #[test]
    fn auth_system_fields_are_flagged_system_and_credentials_hidden() {
        let mut c = Collection::new("users", CollectionType::Auth).unwrap();
        c.fields = auth_system_fields();
        c.fields.push(Field::new("name", FieldType::Text).unwrap());
        let v = c.to_admin_json();
        assert_eq!(
            names(&v),
            [
                "id",
                "created",
                "updated",
                "email",
                "password_hash",
                "verified",
                "emailVisibility",
                "name"
            ]
        );
        let get = |name: &str| {
            v["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["name"] == name)
                .unwrap()
                .clone()
        };
        assert_eq!(
            (
                get("email")["system"].clone(),
                get("email")["hidden"].clone()
            ),
            (json!(true), json!(false))
        );
        assert_eq!(
            (
                get("password_hash")["system"].clone(),
                get("password_hash")["hidden"].clone()
            ),
            (json!(true), json!(true))
        );
        assert_eq!(
            (
                get("verified")["system"].clone(),
                get("verified")["hidden"].clone()
            ),
            (json!(true), json!(true))
        );
        assert_eq!(
            (get("name")["system"].clone(), get("name")["hidden"].clone()),
            (json!(false), json!(false))
        );
        // ...and none of the hidden ones can reach a client
        let visible = c.visible_columns();
        assert!(
            !visible.contains(&"password_hash")
                && !visible.contains(&"verified")
                && visible.contains(&"email")
        );
    }

    #[test]
    fn what_the_studio_sends_back_is_normalised() {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        let mut secret = Field::new("note", FieldType::Text).unwrap();
        secret.options = json!({"hidden": true});
        c.fields = vec![Field::new("title", FieldType::Text).unwrap(), secret];
        let mut sent = c.to_admin_json(); // fetched, then posted back unchanged
        normalize_collection_input(&mut sent).unwrap();
        let back: Collection = serde_json::from_value(sent).unwrap();
        assert_eq!(
            back.fields
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>(),
            ["title", "note"],
            "built-ins dropped, user fields kept"
        );
        assert!(back.fields[1].hidden(), "hidden survived the round trip");
        assert!(back.validate().is_ok());

        // a top-level `hidden` becomes options.hidden; other options are kept
        let mut f = json!({"name": "x", "type": "text", "hidden": true, "options": {"min": 1}});
        normalize_field_input(&mut f).unwrap();
        assert_eq!(
            f,
            json!({"name": "x", "type": "text", "options": {"min": 1, "hidden": true}})
        );
        let mut f = json!({"name": "x", "type": "text", "hidden": false, "system": false});
        normalize_field_input(&mut f).unwrap();
        assert_eq!(f["options"], json!({"hidden": false}));
        assert!(f.get("system").is_none() && f.get("hidden").is_none());
        assert!(normalize_field_input(&mut json!({"hidden": "yes"})).is_err());
        assert!(normalize_field_input(&mut json!({"hidden": true, "options": 5})).is_err());
    }

    #[test]
    fn rules_round_trip_and_keep_unknown_keys() {
        let stored =
            json!({"listRule": "", "viewRule": null, "createRule": "a = 1", "authRule": "x"});
        let rules: Rules = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(rules.list_rule.as_deref(), Some(""));
        assert_eq!(rules.view_rule, None);
        assert_eq!(serde_json::to_value(&rules).unwrap()["authRule"], "x");
        assert_eq!(serde_json::to_value(&rules).unwrap()["createRule"], "a = 1");
    }
}
