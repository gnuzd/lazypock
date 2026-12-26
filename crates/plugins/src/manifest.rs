//! Strict plugin manifest parsing.
//!
//! A manifest is untrusted input: reject unknown fields, oversized documents,
//! unsafe entry paths, wildcard hosts and route collisions before a plugin is
//! ever installed.

use std::collections::HashSet;
use std::path::{Component, Path};
use std::str::FromStr;

use serde::Deserialize;
use serde_json::{Map, Value};

use lazypock_core::{Error, Result};
use lazypock_db::{Collection, CollectionType, Field, FieldType, Ident};

pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const MAX_ROUTES: usize = 64;
pub const MAX_HOOKS: usize = 128;
pub const MAX_CRONS: usize = 128;
pub const MAX_NETWORK_RULES: usize = 32;
pub const MAX_COLLECTIONS: usize = 32;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub entry: String,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub hooks: Vec<Hook>,
    #[serde(default)]
    pub crons: Vec<Cron>,
    #[serde(default)]
    pub collections: Vec<CollectionSpec>,
}

/// A base collection the plugin owns. The host creates it when the plugin is
/// enabled and reconciles the declared fields on every enable.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectionSpec {
    pub name: String,
    #[serde(default)]
    pub fields: Vec<FieldSpec>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSpec {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, rename = "unique")]
    pub is_unique: bool,
    /// Relation target shorthand; sets `options.collectionName`.
    #[serde(default)]
    pub collection: Option<String>,
    /// Field options as stored, e.g. `{ maxSelect = 10, values = ["a"] }`.
    #[serde(default)]
    pub options: Option<toml::Value>,
}

impl CollectionSpec {
    /// Convert to a host collection owned by `plugin_id`, validating it with the
    /// same rules the Studio uses.
    pub fn to_collection(&self, plugin_id: &str) -> Result<Collection> {
        let mut collection = Collection::new(&self.name, CollectionType::Base)?;
        collection.plugin_id = Some(plugin_id.to_string());
        for (position, spec) in self.fields.iter().enumerate() {
            let ty = FieldType::parse(&spec.ty)?;
            let mut options = match &spec.options {
                Some(value) => serde_json::to_value(value)
                    .map_err(|e| bad(format!("field {:?} options are invalid: {e}", spec.name)))?,
                None => Value::Object(Map::new()),
            };
            let object = options
                .as_object_mut()
                .ok_or_else(|| bad(format!("field {:?} options must be a table", spec.name)))?;
            if let Some(target) = &spec.collection {
                if let Some(existing) = object.get("collectionName").and_then(Value::as_str) {
                    if existing != target {
                        return Err(bad(format!(
                            "field {:?} sets both collection = {target:?} and options.collectionName = {existing:?}",
                            spec.name
                        )));
                    }
                }
                object.insert("collectionName".into(), Value::String(target.clone()));
            }
            collection.fields.push(Field {
                id: String::new(),
                name: Ident::new(&spec.name)?,
                ty,
                required: spec.required,
                is_unique: spec.is_unique,
                options,
                position: position as i32,
            });
        }
        collection.validate()?;
        Ok(collection)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    #[serde(default)]
    pub network: Vec<NetworkInput>,
    #[serde(default)]
    pub kv: bool,
    #[serde(default)]
    pub settings: bool,
    #[serde(default)]
    pub secrets: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum NetworkInput {
    Host(String),
    Rule(NetworkRule),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkRule {
    pub host: String,
    #[serde(default = "default_https_port")]
    pub port: u16,
    /// Methods are explicit; a bare hostname grants only `GET`.
    #[serde(default = "default_methods")]
    pub methods: Vec<String>,
    #[serde(default = "default_path_prefix")]
    pub path_prefix: String,
}

fn default_https_port() -> u16 {
    443
}

fn default_methods() -> Vec<String> {
    vec!["GET".to_string()]
}

fn default_path_prefix() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub method: String,
    pub path: String,
    #[serde(default = "default_auth")]
    pub auth: RouteAuth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteAuth {
    Public,
    #[default]
    Authenticated,
    Admin,
}

fn default_auth() -> RouteAuth {
    RouteAuth::Authenticated
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    pub event: HookEvent,
    pub collection: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum HookEvent {
    #[serde(rename = "record.create")]
    RecordCreate,
    #[serde(rename = "record.update")]
    RecordUpdate,
    #[serde(rename = "record.delete")]
    RecordDelete,
}

impl HookEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            HookEvent::RecordCreate => "record.create",
            HookEvent::RecordUpdate => "record.update",
            HookEvent::RecordDelete => "record.delete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cron {
    pub name: String,
    pub schedule: String,
}

impl PluginManifest {
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX_MANIFEST_BYTES {
            return Err(bad("plugin manifest is larger than 64 KiB"));
        }
        let manifest: PluginManifest =
            toml::from_str(text).map_err(|e| bad(format!("invalid plugin manifest: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<()> {
        validate_slug(&self.id, "id", 64)?;
        if self.name.trim().is_empty() || self.name.len() > 128 || self.name.contains('\0') {
            return Err(bad("plugin name must be 1..=128 printable characters"));
        }
        if self.version.is_empty()
            || self.version.len() > 64
            || !self
                .version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        {
            return Err(bad("plugin version is not a valid version string"));
        }
        if self.api != 1 {
            return Err(bad("unsupported plugin api version (expected 1)"));
        }
        validate_relative_path(&self.entry, "entry")?;

        if self.permissions.network.len() > MAX_NETWORK_RULES {
            return Err(bad("too many network permissions"));
        }
        for rule in self.network_rules()? {
            validate_host(&rule.host)?;
            if rule.port == 0 {
                return Err(bad("network permission port must be non-zero"));
            }
            if rule.methods.is_empty() {
                return Err(bad("network permission must allow at least one method"));
            }
            for method in &rule.methods {
                if !allowed_http_method(method) {
                    return Err(bad(format!("unsupported network method: {method}")));
                }
            }
            validate_path_prefix(&rule.path_prefix)?;
        }

        if self.routes.len() > MAX_ROUTES {
            return Err(bad("too many plugin routes"));
        }
        let mut seen_routes = HashSet::new();
        for route in &self.routes {
            if !allowed_http_method(&route.method) {
                return Err(bad(format!("unsupported route method: {}", route.method)));
            }
            validate_route_path(&route.path)?;
            if !seen_routes.insert((route.method.to_ascii_uppercase(), route.path.clone())) {
                return Err(bad(format!(
                    "duplicate plugin route: {} {}",
                    route.method, route.path
                )));
            }
        }

        if self.hooks.len() > MAX_HOOKS {
            return Err(bad("too many plugin hooks"));
        }
        for hook in &self.hooks {
            if hook.collection.is_empty()
                || hook.collection.len() > 128
                || hook.collection.contains('/')
                || hook.collection.contains('\0')
            {
                return Err(bad("invalid hook collection"));
            }
        }

        if self.crons.len() > MAX_CRONS {
            return Err(bad("too many plugin crons"));
        }
        let mut seen_crons = HashSet::new();
        for cron in &self.crons {
            validate_slug(&cron.name, "cron name", 64)?;
            if cron.schedule.trim().is_empty()
                || cron.schedule.len() > 128
                || croner::Cron::from_str(cron.schedule.trim()).is_err()
            {
                return Err(bad("invalid cron schedule"));
            }
            if !seen_crons.insert(cron.name.clone()) {
                return Err(bad(format!("duplicate plugin cron: {}", cron.name)));
            }
        }

        if self.collections.len() > MAX_COLLECTIONS {
            return Err(bad("too many plugin collections"));
        }
        let mut seen_collections = HashSet::new();
        for collection in &self.collections {
            if !seen_collections.insert(collection.name.as_str()) {
                return Err(bad(format!(
                    "duplicate plugin collection: {}",
                    collection.name
                )));
            }
            collection.to_collection(&self.id)?;
        }
        Ok(())
    }

    pub fn network_rules(&self) -> Result<Vec<NetworkRule>> {
        let mut out = Vec::with_capacity(self.permissions.network.len());
        for input in &self.permissions.network {
            out.push(match input {
                NetworkInput::Host(host) => NetworkRule {
                    host: host.trim().to_ascii_lowercase(),
                    port: default_https_port(),
                    methods: default_methods(),
                    path_prefix: default_path_prefix(),
                },
                NetworkInput::Rule(rule) => NetworkRule {
                    host: rule.host.trim().to_ascii_lowercase(),
                    port: rule.port,
                    methods: rule
                        .methods
                        .iter()
                        .map(|m| m.to_ascii_uppercase())
                        .collect(),
                    path_prefix: rule.path_prefix.clone(),
                },
            });
        }
        Ok(out)
    }

    pub fn can_use_kv(&self) -> bool {
        self.permissions.kv
    }

    pub fn can_use_settings(&self) -> bool {
        self.permissions.settings
    }

    pub fn can_use_secrets(&self) -> bool {
        self.permissions.secrets
    }
}

fn bad(msg: impl Into<String>) -> Error {
    Error::Validation(msg.into())
}

fn validate_slug(value: &str, what: &str, max: usize) -> Result<()> {
    if value.is_empty() || value.len() > max {
        return Err(bad(format!("invalid {what}")));
    }
    let mut chars = value.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(bad(format!("invalid {what}")));
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        return Err(bad(format!("invalid {what}")));
    }
    Ok(())
}

fn validate_relative_path(value: &str, what: &str) -> Result<()> {
    if value.is_empty() || value.len() > 128 || value.contains('\\') || value.contains('\0') {
        return Err(bad(format!("invalid {what}")));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return Err(bad(format!("{what} must be relative")));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(bad(format!("{what} contains an unsafe path component")));
        }
    }
    Ok(())
}

fn validate_host(host: &str) -> Result<()> {
    if host.is_empty() || host.len() > 253 {
        return Err(bad("invalid network host"));
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains('*') || host.contains('/') {
        return Err(bad("network host must be an exact hostname (no wildcards)"));
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
    {
        return Err(bad("invalid network host"));
    }
    if host
        .split('.')
        .any(|label| label.is_empty() || label.len() > 63)
    {
        return Err(bad("invalid network host"));
    }
    Ok(())
}

fn validate_path_prefix(prefix: &str) -> Result<()> {
    if !prefix.starts_with('/')
        || prefix.len() > 256
        || prefix.contains("..")
        || prefix.contains('?')
        || prefix.contains('#')
        || prefix.chars().any(|c| c.is_whitespace() || c == '\0')
    {
        return Err(bad("invalid network path prefix"));
    }
    Ok(())
}

fn validate_route_path(path: &str) -> Result<()> {
    if let Some(prefix) = path.strip_suffix('*') {
        if !prefix.ends_with('/') {
            return Err(bad("invalid route wildcard"));
        }
        validate_path_prefix(prefix)?;
        if prefix == "/api" || prefix.starts_with("/api/") {
            return Err(bad("plugin routes may not overlap the /api namespace"));
        }
        return Ok(());
    }
    if path.contains('*') {
        return Err(bad("invalid route wildcard"));
    }
    validate_path_prefix(path)?;
    if path == "/api" || path.starts_with("/api/") {
        return Err(bad("plugin routes may not overlap the /api namespace"));
    }
    Ok(())
}

pub fn allowed_http_method(method: &str) -> bool {
    matches!(
        method.to_ascii_uppercase().as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(extra: &str) -> String {
        format!(
            r#"
id = "payments"
name = "Payments"
version = "1.2.3"
api = 1
entry = "plugin.wasm"
{extra}
"#
        )
    }

    #[test]
    fn parses_minimal_manifest_with_deny_defaults() {
        let m = PluginManifest::parse(&sample("")).unwrap();
        assert_eq!(m.id, "payments");
        assert!(!m.can_use_kv());
        assert!(!m.can_use_secrets());
        assert!(m.network_rules().unwrap().is_empty());
    }

    #[test]
    fn rejects_invalid_cron_schedule() {
        let text = b"id = \"demo\"\nname = \"Demo\"\nversion = \"1.0.0\"\napi = 1\nentry = \"plugin.wasm\"\n[[crons]]\nname = \"bad\"\nschedule = \"not a cron\"\n";
        assert!(PluginManifest::parse(std::str::from_utf8(text).unwrap()).is_err());
    }

    #[test]
    fn rejects_unknown_fields_and_permissions() {
        assert!(PluginManifest::parse(&sample("unknown = true")).is_err());
        assert!(PluginManifest::parse(&sample("[permissions]\nfilesystem = true")).is_err());
    }

    #[test]
    fn rejects_unsafe_entry_paths() {
        for entry in [
            "../plugin.wasm",
            "/plugin.wasm",
            "a/../../b.wasm",
            "C:\\x.wasm",
        ] {
            let text =
                sample("").replace("entry = \"plugin.wasm\"", &format!("entry = \"{entry}\""));
            assert!(PluginManifest::parse(&text).is_err(), "{entry}");
        }
    }

    #[test]
    fn rejects_wildcard_hosts_and_bad_methods() {
        let wildcard = sample("[[permissions.network]]\nhost = \"*.example.com\"");
        assert!(PluginManifest::parse(&wildcard).is_err());
        let bad_method =
            sample("[[permissions.network]]\nhost = \"api.example.com\"\nmethods = [\"TRACE\"]");
        assert!(PluginManifest::parse(&bad_method).is_err());
    }

    #[test]
    fn bare_network_host_grants_only_get() {
        let m = PluginManifest::parse(
            &sample("network = [\"api.example.com\"]")
                .replace("network =", "[permissions]\nnetwork ="),
        )
        .unwrap();
        let rules = m.network_rules().unwrap();
        assert_eq!(rules[0].methods, vec!["GET"]);
        assert_eq!(rules[0].port, 443);
        assert_eq!(rules[0].path_prefix, "/");
    }

    #[test]
    fn rejects_api_route_and_duplicates() {
        let api_route =
            sample("[[routes]]\nmethod = \"GET\"\npath = \"/api/secret\"\nfallback = true");
        assert!(PluginManifest::parse(&api_route).is_err());
        let duplicate = sample(
            "[[routes]]\nmethod = \"GET\"\npath = \"/hook\"\n[[routes]]\nmethod = \"GET\"\npath = \"/hook\"",
        );
        assert!(PluginManifest::parse(&duplicate).is_err());
        let ok = sample("[[routes]]\nmethod = \"post\"\npath = \"/webhooks/pay\"");
        let m = PluginManifest::parse(&ok).unwrap();
        assert_eq!(m.routes[0].auth, RouteAuth::Authenticated);
    }

    #[test]
    fn declares_collections() {
        let m = PluginManifest::parse(&sample(
            "[[collections]]\nname = \"tickets\"\n\n[[collections.fields]]\nname = \"title\"\ntype = \"text\"\nrequired = true\n\n[[collections.fields]]\nname = \"requester\"\ntype = \"relation\"\ncollection = \"app_users\"\noptions = { maxSelect = 3 }\n",
        ))
        .unwrap();
        let c = m.collections[0].to_collection(&m.id).unwrap();
        assert_eq!(c.plugin_id.as_deref(), Some("payments"));
        assert_eq!(c.fields.len(), 2);
        assert!(c.fields[0].required);
        let relation = &c.fields[1];
        assert_eq!(relation.ty, lazypock_db::FieldType::Relation);
        assert_eq!(
            relation
                .options
                .get("collectionName")
                .and_then(Value::as_str),
            Some("app_users")
        );
        assert_eq!(
            relation.options.get("maxSelect").and_then(Value::as_i64),
            Some(3)
        );
    }

    #[test]
    fn rejects_bad_collection_declarations() {
        assert!(
            PluginManifest::parse(&sample(
                "[[collections]]\nname = \"a\"\n[[collections]]\nname = \"a\"\n"
            ))
            .is_err()
        );
        assert!(PluginManifest::parse(&sample("[[collections]]\nname = \"Bad Name\"\n")).is_err());
        assert!(PluginManifest::parse(&sample(
            "[[collections]]\nname = \"a\"\n[[collections.fields]]\nname = \"x\"\ntype = \"nope\"\n"
        ))
        .is_err());
        assert!(PluginManifest::parse(&sample(
            "[[collections]]\nname = \"a\"\n[[collections.fields]]\nname = \"x\"\ntype = \"text\"\noptions = \"bad\"\n"
        ))
        .is_err());
        assert!(
            PluginManifest::parse(&sample("[[collections]]\nname = \"a\"\nunknown = true\n"))
                .is_err()
        );
    }

    #[test]
    fn rejects_oversized_manifest() {
        let mut text = sample("");
        text.push_str(&"# padding\n".repeat(MAX_MANIFEST_BYTES / 8));
        assert!(PluginManifest::parse(&text).is_err());
    }
}
