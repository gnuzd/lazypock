//! Plugin administration and dynamic plugin routes.
//!
//! Installed bundles are re-verified from `_plugins` on every load: the database
//! is not a trust boundary. Dynamic routes are served by the router fallback so a
//! plugin path can live outside `/api`; the host enforces the route's auth mode
//! before guest code runs.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use base64::Engine as _;
use chrono::Utc;
use croner::Cron as Croner;
use serde::Deserialize;
use serde_json::{Value, json};

use lazypock_core::{Error, Result};
use lazypock_db::plugins as store;
use lazypock_db::plugins::{NewPlugin, PluginRecord, PluginSummary};
use lazypock_db::{Collection, FieldType, Ident, RequestContext, SchemaStore};
use lazypock_plugins::{
    DbPluginBackend, HttpResponse, PluginBundle, PluginHostBackend, PluginManifest, PluginRuntime,
    RouteAuth, SandboxConfig, SecretCipher, TrustedKeys,
};

use crate::auth::session;
use crate::error::{ApiError, ApiResult, ok};
use crate::extract::{Superuser, session_of};
use crate::state::AppState;

const PLUGIN_BODY_LIMIT: usize = 4 * 1024 * 1024;
const PLUGIN_INSTALL_BODY_LIMIT: usize = 48 * 1024 * 1024;
const PLUGIN_HTTP_TIMEOUT: Duration = Duration::from_secs(10);

type PluginCache = HashMap<String, (String, Arc<lazypock_plugins::CompiledPlugin>)>;

impl std::fmt::Debug for PluginManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginManager").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct PluginManager {
    db: lazypock_db::Db,
    schemas: SchemaStore,
    runtime: Arc<PluginRuntime>,
    cipher: Option<Arc<SecretCipher>>,
    trusted: TrustedKeys,
    allow_unsigned: bool,
    sandbox: SandboxConfig,
    cache: Arc<Mutex<PluginCache>>,
    cron_next: Arc<Mutex<HashMap<String, i64>>>,
}

impl PluginManager {
    pub fn new(db: lazypock_db::Db, schemas: SchemaStore) -> Self {
        let cipher = match std::env::var("LAZYPOCK_PLUGIN_KEY") {
            Ok(value) => match SecretCipher::from_base64(&value) {
                Ok(cipher) => Some(Arc::new(cipher)),
                Err(error) => {
                    tracing::warn!(%error, "LAZYPOCK_PLUGIN_KEY is invalid; plugin secrets are unavailable");
                    None
                }
            },
            Err(_) => None,
        };
        let mut raw_keys = Vec::new();
        if let Ok(value) = std::env::var("LAZYPOCK_PLUGIN_KEYS") {
            for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                match base64::engine::general_purpose::STANDARD
                    .decode(part)
                    .ok()
                    .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
                {
                    Some(key) => raw_keys.push(key),
                    None => tracing::warn!("ignoring an invalid plugin signing key"),
                }
            }
        }
        let trusted = match TrustedKeys::from_raw(raw_keys) {
            Ok(keys) => keys,
            Err(error) => {
                tracing::warn!(%error, "invalid plugin signing keys; no plugin will verify");
                TrustedKeys::default()
            }
        };
        let allow_unsigned = matches!(
            std::env::var("LAZYPOCK_ALLOW_UNSIGNED_PLUGINS").as_deref(),
            Ok("1") | Ok("true") | Ok("yes")
        );
        if allow_unsigned {
            tracing::warn!(
                "LAZYPOCK_ALLOW_UNSIGNED_PLUGINS is on; unsigned plugins will be accepted"
            );
        }
        let sandbox = SandboxConfig::default();
        let runtime = PluginRuntime::new(sandbox.clone())
            .expect("the fixed plugin wasmtime configuration must be valid");
        Self {
            db,
            schemas,
            runtime: Arc::new(runtime),
            cipher,
            trusted,
            allow_unsigned,
            sandbox,
            cache: Arc::new(Mutex::new(HashMap::new())),
            cron_next: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn bundle(&self, record: &PluginRecord) -> Result<PluginBundle> {
        let bundle = PluginBundle::from_parts(
            record.manifest.as_bytes(),
            record.wasm.clone(),
            record.signature.as_deref(),
            Some(&self.trusted),
            self.allow_unsigned,
        )?;
        if bundle.manifest.id != record.id {
            return Err(Error::Validation(
                "stored plugin id does not match its manifest".into(),
            ));
        }
        if bundle.sha256 != record.sha256 {
            return Err(Error::Validation(
                "stored plugin hash does not match its bytes".into(),
            ));
        }
        Ok(bundle)
    }

    fn cached(&self, record: &PluginRecord) -> Result<Arc<lazypock_plugins::CompiledPlugin>> {
        if let Some((hash, plugin)) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&record.id)
            .cloned()
            && hash == record.sha256
        {
            return Ok(plugin);
        }
        let bundle = self.bundle(record)?;
        let plugin = Arc::new(self.runtime.compile(&bundle)?);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(record.id.clone(), (record.sha256.clone(), plugin.clone()));
        Ok(plugin)
    }

    fn drop_cache(&self, id: &str) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    async fn compile_in_background(&self, record: PluginRecord) -> Result<()> {
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            let bundle = me.bundle(&record)?;
            me.runtime.compile(&bundle).map(|_| ())
        })
        .await
        .map_err(|e| Error::Internal(format!("plugin compile task failed: {e}")))?
    }

    pub async fn install(
        &self,
        manifest: String,
        wasm: Vec<u8>,
        signature: Option<Vec<u8>>,
    ) -> Result<PluginManifest> {
        let bundle = PluginBundle::from_parts(
            manifest.as_bytes(),
            wasm,
            signature.as_deref(),
            Some(&self.trusted),
            self.allow_unsigned,
        )?;
        let existing = store::list_plugins(&self.db).await?;
        for other in &existing {
            if other.id == bundle.manifest.id {
                continue;
            }
            let Ok(old) = PluginManifest::parse(&other.manifest) else {
                continue;
            };
            for new_route in &bundle.manifest.routes {
                if old
                    .routes
                    .iter()
                    .any(|old_route| routes_overlap(old_route, new_route))
                {
                    return Err(Error::Conflict(format!(
                        "plugin route {} {} is already owned by {}",
                        new_route.method, new_route.path, other.id
                    )));
                }
            }
        }
        let record = PluginRecord {
            id: bundle.manifest.id.clone(),
            name: bundle.manifest.name.clone(),
            version: bundle.manifest.version.clone(),
            api: bundle.manifest.api as i32,
            manifest,
            wasm: bundle.wasm,
            sha256: bundle.sha256,
            signature,
            enabled: false,
        };
        self.compile_in_background(record.clone()).await?;
        store::upsert_plugin(
            &self.db,
            &NewPlugin {
                id: &record.id,
                name: &record.name,
                version: &record.version,
                api: record.api,
                manifest: &record.manifest,
                wasm: &record.wasm,
                sha256: &record.sha256,
                signature: record.signature.as_deref(),
            },
        )
        .await?;
        self.drop_cache(&record.id);
        Ok(bundle.manifest)
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        let record = store::get_plugin(&self.db, id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        if enabled {
            self.compile_in_background(record.clone()).await?;
            let manifest = self.bundle(&record)?.manifest;
            self.reconcile_collections(&manifest).await?;
        }
        if !store::set_plugin_enabled(&self.db, id, enabled).await? {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        if !enabled {
            self.drop_cache(id);
        }
        Ok(())
    }

    /// Create or adopt the collections a manifest declares and add/update its
    /// fields. Existing collections owned by another owner (or the user) are a
    /// conflict; field column types are never migrated automatically.
    async fn reconcile_collections(&self, manifest: &PluginManifest) -> Result<()> {
        let plugin_id = manifest.id.as_str();
        let declared: HashSet<&str> = manifest
            .collections
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        let mut prepared = Vec::with_capacity(manifest.collections.len());
        for spec in &manifest.collections {
            let collection = spec.to_collection(plugin_id)?;
            for field in &collection.fields {
                if field.ty != FieldType::Relation {
                    continue;
                }
                let target = field
                    .options
                    .get("collectionName")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !declared.contains(target) && self.schemas.get(target).is_none() {
                    return Err(Error::Validation(format!(
                        "collection {} field {} references unknown collection {target}",
                        collection.name, field.name
                    )));
                }
            }
            if let Some(existing) = self.schemas.get(collection.name.as_str()) {
                if existing.plugin_id.as_deref() != Some(plugin_id) {
                    return Err(Error::Conflict(format!(
                        "collection {} already exists and is not owned by plugin {plugin_id}",
                        collection.name
                    )));
                }
                if existing.ty != collection.ty {
                    return Err(Error::Conflict(format!(
                        "collection {} has a different type than the plugin declares",
                        collection.name
                    )));
                }
                for field in &collection.fields {
                    let Some(current) = existing.fields.iter().find(|f| f.name == field.name)
                    else {
                        continue;
                    };
                    let old_type = current.ty.column_type(&current.options)?;
                    let new_type = field.ty.column_type(&field.options)?;
                    if current.ty != field.ty || old_type != new_type {
                        return Err(Error::Conflict(format!(
                            "collection {} field {} would change its column type; remove or migrate it manually",
                            collection.name, field.name
                        )));
                    }
                }
            }
            prepared.push(collection);
        }

        for collection in prepared {
            let name = collection.name.clone();
            if let Some(existing) = self.schemas.get(name.as_str()) {
                for field in &collection.fields {
                    match existing.fields.iter().find(|f| f.name == field.name) {
                        None => {
                            self.schemas.add_field(&name, field).await?;
                        }
                        Some(current) => {
                            if current.required != field.required
                                || current.is_unique != field.is_unique
                                || current.options != field.options
                            {
                                let mut updated = field.clone();
                                updated.id = current.id.clone();
                                updated.position = current.position;
                                self.schemas.update_field(&name, &updated).await?;
                            }
                        }
                    }
                }
            } else {
                self.schemas.create(&collection).await?;
            }
        }
        Ok(())
    }

    pub async fn delete(&self, id: &str, purge_collections: bool) -> Result<()> {
        let exists = store::get_plugin(&self.db, id).await?.is_some();
        if !exists {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        if purge_collections {
            self.purge_collections(id).await?;
        }
        if !store::delete_plugin(&self.db, id).await? {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        self.drop_cache(id);
        Ok(())
    }

    /// Drop the collections this plugin owns. Refuses while another collection
    /// (a user addition or another plugin) has a relation pointing at one.
    async fn purge_collections(&self, plugin_id: &str) -> Result<()> {
        let snapshot = self.schemas.cache().snapshot();
        let targets: HashSet<&str> = snapshot
            .iter()
            .filter(|c| c.plugin_id.as_deref() == Some(plugin_id))
            .map(|c| c.name.as_str())
            .collect();
        if targets.is_empty() {
            return Ok(());
        }
        for collection in snapshot.iter() {
            let owned = collection.plugin_id.as_deref() == Some(plugin_id);
            for field in &collection.fields {
                if field.ty != FieldType::Relation {
                    continue;
                }
                let Some(target) = field.options.get("collectionName").and_then(Value::as_str)
                else {
                    continue;
                };
                if targets.contains(target) && !owned {
                    return Err(Error::Conflict(format!(
                        "collection {target} is referenced by {}.{}; remove that relation first",
                        collection.name, field.name
                    )));
                }
            }
        }
        let mut names: Vec<String> = targets.iter().map(|name| (*name).to_string()).collect();
        names.sort();
        for name in names {
            self.schemas.delete(&Ident::new(&name)?).await?;
        }
        Ok(())
    }

    pub async fn set_setting(&self, id: &str, key: &str, value: &str) -> Result<()> {
        validate_key(key)?;
        if store::get_plugin(&self.db, id).await?.is_none() {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        store::setting_set(&self.db, id, key, value).await
    }

    pub async fn set_secret(&self, id: &str, key: &str, value: &str) -> Result<()> {
        validate_key(key)?;
        if store::get_plugin(&self.db, id).await?.is_none() {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| Error::Config("LAZYPOCK_PLUGIN_KEY is not configured".into()))?;
        let encrypted = cipher.encrypt(id, value)?;
        store::secret_set_encrypted(&self.db, id, key, &encrypted).await
    }

    pub async fn delete_secret(&self, id: &str, key: &str) -> Result<()> {
        validate_key(key)?;
        store::secret_delete(&self.db, id, key).await
    }

    /// Run every enabled plugin hook that claims `event` for `collection`.
    /// Plugins run in id order; a throwing plugin refuses the write.
    pub async fn before_record(
        &self,
        event: &str,
        collection: &Collection,
        ctx: &RequestContext,
        record: &mut Value,
    ) -> Result<()> {
        let summaries = store::list_plugins(&self.db).await?;
        for summary in summaries.into_iter().filter(|p| p.enabled) {
            let Ok(manifest) = PluginManifest::parse(&summary.manifest) else {
                continue;
            };
            let matches = manifest.hooks.iter().any(|hook| {
                hook.event.as_str() == event
                    && (hook.collection == collection.name.as_str() || hook.collection == "*")
            });
            if !matches {
                continue;
            }
            let Some(record_row) = store::get_plugin(&self.db, &summary.id).await? else {
                continue;
            };
            if !record_row.enabled {
                continue;
            }
            let payload = serde_json::to_vec(&json!({
                "event": event,
                "collection": collection.name,
                "record": record,
                "auth": crate::hooks::auth(ctx),
            }))
            .map_err(|e| Error::Internal(format!("plugin hook payload: {e}")))?;
            let output = self
                .run_hook(record_row, event, collection.name.as_str(), payload)
                .await?;
            if output.is_empty() {
                continue;
            }
            let rewritten: Value = serde_json::from_slice(&output).map_err(|e| {
                Error::Validation(format!("plugin hook returned invalid JSON: {e}"))
            })?;
            if event == "record.delete" || rewritten.is_null() {
                continue;
            }
            if !rewritten.is_object() {
                return Err(Error::Validation(
                    "plugin hook must return a JSON object or null".into(),
                ));
            }
            *record = rewritten;
        }
        Ok(())
    }

    async fn run_hook(
        &self,
        record: PluginRecord,
        event: &str,
        collection: &str,
        payload: Vec<u8>,
    ) -> Result<Vec<u8>> {
        let me = self.clone();
        let handle = tokio::runtime::Handle::current();
        let event = event.to_string();
        let collection = collection.to_string();
        let max_response = self.sandbox.max_http_response_bytes;
        tokio::task::spawn_blocking(move || {
            let backend: Arc<dyn PluginHostBackend> = Arc::new(DbPluginBackend::new(
                me.db.clone(),
                handle,
                me.cipher.clone(),
                max_response,
                PLUGIN_HTTP_TIMEOUT,
            ));
            let plugin = me.cached(&record)?;
            me.runtime
                .invoke_hook(&plugin, &event, &collection, payload, backend)
        })
        .await
        .map_err(|e| Error::Internal(format!("plugin hook task failed: {e}")))?
    }

    /// Fire plugin cron jobs whose manifest schedule is due. The next-run clock
    /// is in memory and keyed by bundle hash, so replacing a bundle reschedules.
    pub async fn run_due_crons(&self) -> Result<usize> {
        let summaries = store::list_plugins(&self.db).await?;
        let now = Utc::now().timestamp();
        let mut due = Vec::new();
        {
            let mut clocks = self.cron_next.lock().unwrap_or_else(|e| e.into_inner());
            for summary in summaries.into_iter().filter(|p| p.enabled) {
                let Ok(manifest) = PluginManifest::parse(&summary.manifest) else {
                    continue;
                };
                for cron in manifest.crons {
                    let key = format!("{}:{}:{}", summary.id, summary.sha256, cron.name);
                    let next = *clocks
                        .entry(key.clone())
                        .or_insert_with(|| next_cron_ts(&cron.schedule).unwrap_or(i64::MAX));
                    if now >= next {
                        let next_ts = next_cron_ts(&cron.schedule).unwrap_or(i64::MAX);
                        clocks.insert(key, next_ts);
                        due.push((summary.id.clone(), cron.name));
                    }
                }
            }
        }
        let mut ran = 0;
        for (id, name) in due {
            let Some(record) = store::get_plugin(&self.db, &id).await? else {
                continue;
            };
            if !record.enabled {
                continue;
            }
            match self.run_cron(record, name.clone()).await {
                Ok(()) => {
                    ran += 1;
                    tracing::info!(plugin = %id, cron = %name, "plugin cron ran");
                }
                Err(error) => {
                    tracing::warn!(plugin = %id, cron = %name, %error, "plugin cron failed");
                }
            }
        }
        Ok(ran)
    }

    async fn run_cron(&self, record: PluginRecord, name: String) -> Result<()> {
        let me = self.clone();
        let handle = tokio::runtime::Handle::current();
        let max_response = self.sandbox.max_http_response_bytes;
        tokio::task::spawn_blocking(move || {
            let backend: Arc<dyn PluginHostBackend> = Arc::new(DbPluginBackend::new(
                me.db.clone(),
                handle,
                me.cipher.clone(),
                max_response,
                PLUGIN_HTTP_TIMEOUT,
            ));
            let plugin = me.cached(&record)?;
            me.runtime.invoke_cron(&plugin, &name, backend)
        })
        .await
        .map_err(|e| Error::Internal(format!("plugin cron task failed: {e}")))?
    }

    pub async fn invoke(
        &self,
        id: &str,
        method: String,
        path: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<HttpResponse> {
        let record = store::get_plugin(&self.db, id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        if !record.enabled {
            return Err(Error::NotFound(format!("plugin {id}")));
        }
        let me = self.clone();
        let handle = tokio::runtime::Handle::current();
        let max_response = self.sandbox.max_http_response_bytes;
        tokio::task::spawn_blocking(move || {
            let backend: Arc<dyn PluginHostBackend> = Arc::new(DbPluginBackend::new(
                me.db.clone(),
                handle,
                me.cipher.clone(),
                max_response,
                PLUGIN_HTTP_TIMEOUT,
            ));
            let plugin = me.cached(&record)?;
            me.runtime
                .invoke_route(&plugin, &method, &path, headers, body, backend)
        })
        .await
        .map_err(|e| Error::Internal(format!("plugin task failed: {e}")))?
    }
}

pub fn config(r: Router<AppState>) -> Router<AppState> {
    r.route("/api/plugins", get(list).post(install))
        .route("/api/plugins/{id}", delete(remove))
        .route("/api/plugins/{id}/enabled", put(set_enabled))
        .route(
            "/api/plugins/{id}/settings/{key}",
            get(get_setting).put(put_setting),
        )
        .route(
            "/api/plugins/{id}/secrets/{key}",
            put(put_secret).delete(delete_secret),
        )
        .layer(DefaultBodyLimit::max(PLUGIN_INSTALL_BODY_LIMIT))
}

fn next_cron_ts(schedule: &str) -> Option<i64> {
    let cron = Croner::from_str(schedule.trim()).ok()?;
    cron.find_next_occurrence(&Utc::now(), false)
        .ok()
        .map(|time| time.timestamp())
}

fn validate_key(key: &str) -> Result<()> {
    if key.is_empty() || key.len() > 128 || key.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::Validation("plugin key is invalid".into()));
    }
    Ok(())
}

#[derive(Deserialize)]
struct ValueRequest {
    value: String,
}

async fn get_setting(
    State(state): State<AppState>,
    _admin: Superuser,
    Path((id, key)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    validate_key(&key)?;
    if store::get_plugin(&state.db, &id).await?.is_none() {
        return Err(Error::NotFound(format!("plugin {id}")).into());
    }
    let value = store::setting_get(&state.db, &id, &key).await?;
    Ok(ok(json!({ "id": id, "key": key, "value": value })))
}

async fn put_setting(
    State(state): State<AppState>,
    _admin: Superuser,
    Path((id, key)): Path<(String, String)>,
    Json(body): Json<ValueRequest>,
) -> ApiResult<Json<Value>> {
    state.plugins.set_setting(&id, &key, &body.value).await?;
    Ok(ok(json!({ "id": id, "key": key })))
}

async fn put_secret(
    State(state): State<AppState>,
    _admin: Superuser,
    Path((id, key)): Path<(String, String)>,
    Json(body): Json<ValueRequest>,
) -> ApiResult<Json<Value>> {
    state.plugins.set_secret(&id, &key, &body.value).await?;
    Ok(ok(json!({ "id": id, "key": key, "configured": true })))
}

async fn delete_secret(
    State(state): State<AppState>,
    _admin: Superuser,
    Path((id, key)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    state.plugins.delete_secret(&id, &key).await?;
    Ok(ok(json!({ "id": id, "key": key, "deleted": true })))
}

async fn list(State(state): State<AppState>, _admin: Superuser) -> ApiResult<Json<Value>> {
    let items = store::list_plugins(&state.db).await?;
    let items: Vec<Value> = items
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "version": p.version,
                "api": p.api,
                "sha256": p.sha256,
                "enabled": p.enabled,
            })
        })
        .collect();
    Ok(ok(json!({ "plugins": items })))
}

#[derive(Deserialize)]
struct InstallRequest {
    manifest: String,
    wasm: String,
    signature: Option<String>,
}

async fn install(
    State(state): State<AppState>,
    _admin: Superuser,
    Json(body): Json<InstallRequest>,
) -> ApiResult<Json<Value>> {
    let wasm = base64::engine::general_purpose::STANDARD
        .decode(body.wasm.trim())
        .map_err(|_| Error::BadRequest("wasm must be base64".into()))?;
    let signature = match body.signature {
        Some(value) => Some(
            base64::engine::general_purpose::STANDARD
                .decode(value.trim())
                .map_err(|_| Error::BadRequest("signature must be base64".into()))?,
        ),
        None => None,
    };
    let manifest = state
        .plugins
        .install(body.manifest, wasm, signature)
        .await?;
    Ok(ok(json!({
        "id": manifest.id,
        "name": manifest.name,
        "version": manifest.version,
        "enabled": false,
    })))
}

#[derive(Deserialize)]
struct RemoveQuery {
    #[serde(default)]
    purge_collections: bool,
}

async fn remove(
    State(state): State<AppState>,
    _admin: Superuser,
    Path(id): Path<String>,
    Query(query): Query<RemoveQuery>,
) -> ApiResult<Json<Value>> {
    state.plugins.delete(&id, query.purge_collections).await?;
    Ok(ok(json!({ "deleted": id })))
}

#[derive(Deserialize)]
struct EnabledRequest {
    enabled: bool,
}

async fn set_enabled(
    State(state): State<AppState>,
    _admin: Superuser,
    Path(id): Path<String>,
    Json(body): Json<EnabledRequest>,
) -> ApiResult<Json<Value>> {
    state.plugins.set_enabled(&id, body.enabled).await?;
    Ok(ok(json!({ "id": id, "enabled": body.enabled })))
}

fn route_matches(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => path.starts_with(prefix),
        None => pattern == path,
    }
}

fn routes_overlap(
    old_route: &lazypock_plugins::Route,
    new_route: &lazypock_plugins::Route,
) -> bool {
    if !old_route.method.eq_ignore_ascii_case(&new_route.method) {
        return false;
    }
    let old_prefix = old_route.path.strip_suffix('*');
    let new_prefix = new_route.path.strip_suffix('*');
    match (old_prefix, new_prefix) {
        (None, None) => old_route.path == new_route.path,
        (Some(prefix), None) => new_route.path.starts_with(prefix),
        (None, Some(prefix)) => old_route.path.starts_with(prefix),
        (Some(a), Some(b)) => a.starts_with(b) || b.starts_with(a),
    }
}

fn route_for<'a>(
    plugins: &'a [PluginSummary],
    method: &str,
    path: &str,
) -> Option<(&'a PluginSummary, lazypock_plugins::Route)> {
    for exact_only in [true, false] {
        for summary in plugins.iter().filter(|p| p.enabled) {
            let Ok(manifest) = PluginManifest::parse(&summary.manifest) else {
                continue;
            };
            if let Some(route) = manifest.routes.iter().find(|r| {
                r.method.eq_ignore_ascii_case(method)
                    && (r.path.ends_with('*') != exact_only)
                    && route_matches(&r.path, path)
            }) {
                return Some((summary, route.clone()));
            }
        }
    }
    None
}

fn bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

async fn authorize(
    state: &AppState,
    headers: &axum::http::HeaderMap,
    method: &Method,
    auth: RouteAuth,
) -> Result<()> {
    let superuser = bearer(headers).is_some_and(|token| state.auth.verify_session(token).is_ok());
    match auth {
        RouteAuth::Public => Ok(()),
        RouteAuth::Admin => superuser.then_some(()).ok_or_else(|| {
            Error::Unauthorized("plugin admin route requires a studio token".into())
        }),
        RouteAuth::Authenticated => {
            if superuser {
                return Ok(());
            }
            let credentials = session::credentials(headers).ok_or_else(|| {
                Error::Unauthorized("plugin route requires authentication".into())
            })?;
            if credentials.from_cookie
                && session::is_write(method)
                && !session::origin_allowed(headers, &state.config.auth)
            {
                return Err(Error::Forbidden(
                    "this origin may not write with a session cookie".into(),
                ));
            }
            session_of(state, &credentials.token)
                .await
                .map_err(|_| Error::Unauthorized("plugin route requires authentication".into()))?;
            Ok(())
        }
    }
}

fn response_from_plugin(response: HttpResponse) -> Response {
    let status = StatusCode::from_u16(response.status)
        .ok()
        .filter(|s| !s.is_informational())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let mut out = Response::builder().status(status);
    for (name, value) in response.headers {
        let Ok(name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        let Ok(value) = HeaderValue::from_str(&value) else {
            continue;
        };
        if name == axum::http::header::SET_COOKIE
            || name == axum::http::header::CONTENT_LENGTH
            || name == axum::http::header::TRANSFER_ENCODING
            || name == axum::http::header::CONNECTION
        {
            continue;
        }
        out = out.header(name, value);
    }
    out.body(Body::from(response.body))
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

/// Router fallback: enabled plugin routes live outside `/api` and are matched by
/// exact method + path from their verified manifests.
pub async fn dispatch(State(state): State<AppState>, req: Request) -> Response {
    match dispatch_inner(state, req).await {
        Ok(response) => response,
        Err(error) => ApiError(error).into_response(),
    }
}

async fn dispatch_inner(state: AppState, req: Request) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let method = parts.method.as_str().to_uppercase();
    let path = parts.uri.path().to_string();
    let plugins = store::list_plugins(&state.db).await?;
    let Some((summary, route)) = route_for(&plugins, &method, &path) else {
        return Err(Error::NotFound("route".into()));
    };
    authorize(&state, &parts.headers, &parts.method, route.auth).await?;

    let body = to_bytes(body, PLUGIN_BODY_LIMIT)
        .await
        .map_err(|_| Error::BadRequest("plugin request body is too large".into()))?;
    let mut headers = Vec::new();
    for (name, value) in &parts.headers {
        let name_str = name.as_str();
        if matches!(name_str, "authorization" | "cookie" | "proxy-authorization") {
            continue;
        }
        let Ok(value) = value.to_str() else {
            continue;
        };
        headers.push((name_str.to_owned(), value.to_owned()));
        if headers.len() > 64 {
            return Err(Error::Validation(
                "plugin request has too many headers".into(),
            ));
        }
    }
    let full_path = match parts.uri.query() {
        Some(query) => format!("{path}?{query}"),
        None => path,
    };
    let response = tokio::time::timeout(
        Duration::from_secs(20),
        state
            .plugins
            .invoke(&summary.id, method, full_path, headers, body.to_vec()),
    )
    .await
    .map_err(|_| Error::Internal("plugin invocation timed out".into()))??;
    Ok(response_from_plugin(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, manifest: &str, enabled: bool) -> PluginSummary {
        PluginSummary {
            id: id.into(),
            name: id.into(),
            version: "1.0.0".into(),
            api: 1,
            manifest: manifest.into(),
            sha256: "x".into(),
            enabled,
        }
    }

    #[test]
    fn picks_the_enabled_plugin_with_matching_route() {
        let off = summary(
            "off",
            "id = \"off\"\nname = \"Off\"\nversion = \"1\"\napi = 1\nentry = \"plugin.wasm\"\n[[routes]]\nmethod = \"GET\"\npath = \"/pay\"\n",
            false,
        );
        let on = summary(
            "on",
            "id = \"on\"\nname = \"On\"\nversion = \"1\"\napi = 1\nentry = \"plugin.wasm\"\n[[routes]]\nmethod = \"GET\"\npath = \"/pay\"\n",
            true,
        );
        let plugins = vec![off, on];
        let (found, route) = route_for(&plugins, "GET", "/pay").unwrap();
        assert_eq!(found.id, "on");
        assert_eq!(route.path, "/pay");
        assert!(route_for(&plugins, "POST", "/pay").is_none());
    }

    #[test]
    fn plugin_response_headers_are_filtered() {
        let response = response_from_plugin(HttpResponse {
            status: 200,
            headers: vec![
                ("content-type".into(), "text/plain".into()),
                ("set-cookie".into(), "evil=1".into()),
                ("bad name".into(), "x".into()),
            ],
            body: b"ok".to_vec(),
        });
        assert!(response.headers().get("content-type").is_some());
        assert!(response.headers().get("set-cookie").is_none());
        assert!(!response.headers().get("bad name").is_some());
    }
}
