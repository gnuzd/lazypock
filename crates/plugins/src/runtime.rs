use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use lazypock_core::{Error, Result};
use tokio::sync::Semaphore;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store, StoreLimitsBuilder};

use crate::bundle::PluginBundle;
use crate::manifest::PluginManifest;
use crate::policy::HttpPolicy;
use crate::store::HostState;

mod bindings {
    use wasmtime::component::bindgen;
    bindgen!({
        path: "wit",
        world: "plugin",
    });
}

#[derive(Debug, Clone)]
pub struct HostHttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Addresses resolved and validated by the runtime. Backends MUST connect
    /// only to these addresses (pinning the DNS result) and MUST NOT follow
    /// redirects.
    pub resolved_addrs: Vec<SocketAddr>,
}

#[derive(Debug, Clone)]
pub struct HostHttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Synchronous host backend. The runtime is invoked from a blocking worker, so
/// backend implementations may block on async work (DB/HTTP) using their own
/// runtime handle.
pub trait PluginHostBackend: Send + Sync {
    fn http_request(&self, plugin_id: &str, request: HostHttpRequest) -> Result<HostHttpResponse>;
    fn kv_get(&self, plugin_id: &str, key: &str) -> Result<Option<Vec<u8>>>;
    fn kv_set(&self, plugin_id: &str, key: &str, value: Vec<u8>) -> Result<()>;
    fn kv_delete(&self, plugin_id: &str, key: &str) -> Result<()>;
    fn record_create(&self, plugin_id: &str, collection: &str, data: Vec<u8>) -> Result<Vec<u8>>;
    fn record_get(&self, plugin_id: &str, collection: &str, id: &str) -> Result<Option<Vec<u8>>>;
    fn record_list(
        &self,
        plugin_id: &str,
        collection: &str,
        filter: &str,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<u8>>;
    fn record_update(
        &self,
        plugin_id: &str,
        collection: &str,
        id: &str,
        data: Vec<u8>,
    ) -> Result<Option<Vec<u8>>>;
    fn record_delete(&self, plugin_id: &str, collection: &str, id: &str) -> Result<bool>;
    fn setting_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>>;
    fn secret_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>>;
    fn log(&self, plugin_id: &str, level: &str, message: &str);
}

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub fuel: u64,
    pub max_memory_bytes: usize,
    pub max_table_elements: usize,
    pub max_instances: usize,
    pub max_concurrent: usize,
    pub max_http_response_bytes: usize,
    pub wall_timeout: Duration,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            fuel: 50_000_000,
            max_memory_bytes: 64 * 1024 * 1024,
            max_table_elements: 16_384,
            max_instances: 4,
            max_concurrent: 4,
            max_http_response_bytes: 4 * 1024 * 1024,
            wall_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub struct PluginRuntime {
    engine: Engine,
    config: SandboxConfig,
    semaphore: Arc<Semaphore>,
}

pub struct CompiledPlugin {
    manifest: PluginManifest,
    component: Component,
    policy: HttpPolicy,
}

impl CompiledPlugin {
    pub fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
}

impl PluginRuntime {
    pub fn new(config: SandboxConfig) -> Result<Self> {
        let mut wasm_config = Config::new();
        wasm_config.consume_fuel(true);
        wasm_config.epoch_interruption(true);
        let engine = Engine::new(&wasm_config).map_err(|e| Error::Validation(e.to_string()))?;
        let weak_engine = engine.weak();
        std::thread::spawn(move || {
            while let Some(engine) = weak_engine.upgrade() {
                std::thread::sleep(Duration::from_millis(10));
                engine.increment_epoch();
            }
        });
        let max_concurrent = config.max_concurrent.max(1);
        Ok(Self {
            engine,
            config,
            semaphore: Arc::new(Semaphore::new(max_concurrent)),
        })
    }

    pub fn compile(&self, bundle: &PluginBundle) -> Result<CompiledPlugin> {
        let manifest = bundle.manifest.clone();
        let policy = HttpPolicy::from_manifest(&manifest)?;
        let component = Component::new(&self.engine, &bundle.wasm)
            .map_err(|e| Error::Validation(format!("invalid plugin wasm component: {e}")))?;
        Ok(CompiledPlugin {
            manifest,
            component,
            policy,
        })
    }

    fn store(
        &self,
        plugin: &CompiledPlugin,
        backend: Arc<dyn PluginHostBackend>,
    ) -> Result<Store<HostState>> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.config.max_memory_bytes)
            .table_elements(self.config.max_table_elements)
            .instances(self.config.max_instances.max(1))
            // A component's shim and adapter modules each carry a table.
            .tables(8)
            .memories(4)
            .build();
        let state = HostState {
            plugin_id: plugin.manifest.id.clone(),
            permissions: plugin.manifest.permissions.clone(),
            policy: plugin.policy.clone(),
            backend,
            limits,
            max_http_response_bytes: self.config.max_http_response_bytes,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(self.config.fuel)
            .map_err(|e| Error::Validation(e.to_string()))?;
        let ticks = (self.config.wall_timeout.as_millis() as u64 / 10).max(1) + 1;
        store.set_epoch_deadline(ticks);
        Ok(store)
    }

    fn instantiate(
        &self,
        store: &mut Store<HostState>,
        plugin: &CompiledPlugin,
    ) -> Result<bindings::Plugin> {
        let mut linker = Linker::new(&self.engine);
        bindings::Plugin::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |s| s)
            .map_err(|e| Error::Validation(e.to_string()))?;
        bindings::Plugin::instantiate(store, &plugin.component, &linker)
            .map_err(|e| Error::Validation(format!("plugin does not satisfy plugin world: {e}")))
    }

    pub fn init(&self, plugin: &CompiledPlugin, backend: Arc<dyn PluginHostBackend>) -> Result<()> {
        let _permit = self
            .semaphore
            .try_acquire()
            .map_err(|_| Error::Validation("plugin concurrency limit reached".into()))?;
        let mut store = self.store(plugin, backend)?;
        let bindings = self.instantiate(&mut store, plugin)?;
        bindings
            .call_init(&mut store)
            .map_err(|e| Error::Validation(format!("plugin init trapped: {e}")))?
            .map_err(|e| Error::Validation(format!("plugin init failed: {e}")))
    }

    pub fn invoke_hook(
        &self,
        plugin: &CompiledPlugin,
        event: &str,
        collection: &str,
        payload: Vec<u8>,
        backend: Arc<dyn PluginHostBackend>,
    ) -> Result<Vec<u8>> {
        if payload.len() > 1024 * 1024 {
            return Err(Error::Validation(
                "plugin hook payload exceeds sandbox limit".into(),
            ));
        }
        let _permit = self
            .semaphore
            .try_acquire()
            .map_err(|_| Error::Validation("plugin concurrency limit reached".into()))?;
        let mut store = self.store(plugin, backend)?;
        let bindings = self.instantiate(&mut store, plugin)?;
        let response = bindings
            .call_handle_hook(&mut store, event, collection, &payload)
            .map_err(|e| Error::Validation(format!("plugin hook trapped: {e}")))?
            .map_err(|e| Error::Validation(format!("plugin hook failed: {e}")))?;
        if response.len() > self.config.max_http_response_bytes {
            return Err(Error::Validation(
                "plugin hook response exceeds sandbox limit".into(),
            ));
        }
        Ok(response)
    }

    pub fn invoke_cron(
        &self,
        plugin: &CompiledPlugin,
        name: &str,
        backend: Arc<dyn PluginHostBackend>,
    ) -> Result<()> {
        let _permit = self
            .semaphore
            .try_acquire()
            .map_err(|_| Error::Validation("plugin concurrency limit reached".into()))?;
        let mut store = self.store(plugin, backend)?;
        let bindings = self.instantiate(&mut store, plugin)?;
        bindings
            .call_handle_cron(&mut store, name)
            .map_err(|e| Error::Validation(format!("plugin cron trapped: {e}")))?
            .map_err(|e| Error::Validation(format!("plugin cron failed: {e}")))
    }

    pub fn invoke_route(
        &self,
        plugin: &CompiledPlugin,
        method: &str,
        path: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        backend: Arc<dyn PluginHostBackend>,
    ) -> Result<HttpResponse> {
        let _permit = self
            .semaphore
            .try_acquire()
            .map_err(|_| Error::Validation("plugin concurrency limit reached".into()))?;
        let mut store = self.store(plugin, backend)?;
        let bindings = self.instantiate(&mut store, plugin)?;
        let response = bindings
            .call_handle_route(&mut store, method, path, &headers, &body)
            .map_err(|e| Error::Validation(format!("plugin route trapped: {e}")))?
            .map_err(|e| Error::Validation(format!("plugin route failed: {e}")))?;
        if response.body.len() > self.config.max_http_response_bytes {
            return Err(Error::Validation(
                "plugin response body exceeds sandbox limit".into(),
            ));
        }
        if response.headers.len() > 128 {
            return Err(Error::Validation(
                "plugin response headers exceed sandbox limit".into(),
            ));
        }
        Ok(HttpResponse {
            status: response.status,
            headers: response.headers,
            body: response.body,
        })
    }
}

impl bindings::lazypock::plugin::host::Host for HostState {
    fn http_fetch(
        &mut self,
        req: bindings::lazypock::plugin::host::HttpRequest,
    ) -> std::result::Result<bindings::lazypock::plugin::host::HttpResponse, String> {
        HostState::http_request(self, req.method, req.url, req.headers, req.body).map(|r| {
            bindings::lazypock::plugin::host::HttpResponse {
                status: r.status,
                headers: r.headers,
                body: r.body,
            }
        })
    }

    fn kv_get(&mut self, key: String) -> std::result::Result<Option<Vec<u8>>, String> {
        HostState::check_kv(self)
            .map_err(|_| "kv capability not granted".to_string())
            .and_then(|_| {
                self.backend
                    .kv_get(&self.plugin_id, &key)
                    .map_err(|e| e.to_string())
            })
    }

    fn kv_set(&mut self, key: String, value: Vec<u8>) -> std::result::Result<(), String> {
        HostState::check_kv(self)
            .map_err(|_| "kv capability not granted".to_string())
            .and_then(|_| {
                self.backend
                    .kv_set(&self.plugin_id, &key, value)
                    .map_err(|e| e.to_string())
            })
    }

    fn kv_delete(&mut self, key: String) -> std::result::Result<(), String> {
        HostState::check_kv(self)
            .map_err(|_| "kv capability not granted".to_string())
            .and_then(|_| {
                self.backend
                    .kv_delete(&self.plugin_id, &key)
                    .map_err(|e| e.to_string())
            })
    }

    fn record_create(
        &mut self,
        collection: String,
        data: Vec<u8>,
    ) -> std::result::Result<Vec<u8>, String> {
        HostState::record_create(self, collection, data)
    }

    fn record_get(
        &mut self,
        collection: String,
        id: String,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        HostState::record_get(self, collection, id)
    }

    fn record_list(
        &mut self,
        collection: String,
        filter: String,
        page: u32,
        per_page: u32,
    ) -> std::result::Result<Vec<u8>, String> {
        HostState::record_list(self, collection, filter, page, per_page)
    }

    fn record_update(
        &mut self,
        collection: String,
        id: String,
        data: Vec<u8>,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        HostState::record_update(self, collection, id, data)
    }

    fn record_delete(
        &mut self,
        collection: String,
        id: String,
    ) -> std::result::Result<bool, String> {
        HostState::record_delete(self, collection, id)
    }

    fn setting_get(&mut self, key: String) -> std::result::Result<Option<String>, String> {
        HostState::check_settings(self)
            .map_err(|_| "settings capability not granted".to_string())
            .and_then(|_| {
                self.backend
                    .setting_get(&self.plugin_id, &key)
                    .map_err(|e| e.to_string())
            })
    }

    fn secret_get(&mut self, key: String) -> std::result::Result<Option<String>, String> {
        HostState::check_secrets(self)
            .map_err(|_| "secrets capability not granted".to_string())
            .and_then(|_| {
                self.backend
                    .secret_get(&self.plugin_id, &key)
                    .map_err(|e| e.to_string())
            })
    }

    fn log(&mut self, level: bindings::lazypock::plugin::host::LogLevel, message: String) {
        let level = format!("{level:?}").to_lowercase();
        let message = crate::secrets::sanitize_log_message(&message);
        self.backend.log(&self.plugin_id, &level, &message);
    }

    fn now_unix_ms(&mut self) -> u64 {
        HostState::now_unix_ms(self)
    }

    fn random_bytes(&mut self, len: u32) -> std::result::Result<Vec<u8>, String> {
        HostState::random_bytes(self, len as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopBackend;

    impl PluginHostBackend for NoopBackend {
        fn http_request(
            &self,
            _plugin_id: &str,
            _request: HostHttpRequest,
        ) -> Result<HostHttpResponse> {
            Err(Error::Forbidden("network disabled in test".into()))
        }
        fn kv_get(&self, _plugin_id: &str, _key: &str) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn kv_set(&self, _plugin_id: &str, _key: &str, _value: Vec<u8>) -> Result<()> {
            Ok(())
        }
        fn kv_delete(&self, _plugin_id: &str, _key: &str) -> Result<()> {
            Ok(())
        }
        fn record_create(
            &self,
            _plugin_id: &str,
            _collection: &str,
            _data: Vec<u8>,
        ) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
        fn record_get(
            &self,
            _plugin_id: &str,
            _collection: &str,
            _id: &str,
        ) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn record_list(
            &self,
            _plugin_id: &str,
            _collection: &str,
            _filter: &str,
            _page: u32,
            _per_page: u32,
        ) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
        fn record_update(
            &self,
            _plugin_id: &str,
            _collection: &str,
            _id: &str,
            _data: Vec<u8>,
        ) -> Result<Option<Vec<u8>>> {
            Ok(None)
        }
        fn record_delete(&self, _plugin_id: &str, _collection: &str, _id: &str) -> Result<bool> {
            Ok(false)
        }
        fn setting_get(&self, _plugin_id: &str, _key: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn secret_get(&self, _plugin_id: &str, _key: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn log(&self, _plugin_id: &str, _level: &str, _message: &str) {}
    }

    const MANIFEST: &[u8] =
        b"id = \"guest\"\nname = \"Guest\"\nversion = \"0.1.0\"\napi = 1\nentry = \"guest.wasm\"\n";

    #[test]
    fn guest_component_runs_init_and_route_under_sandbox() {
        let wasm = include_bytes!("../tests/fixtures/guest.wasm").to_vec();
        let bundle = PluginBundle::from_parts(MANIFEST, wasm, None, None, true).unwrap();
        let runtime = PluginRuntime::new(SandboxConfig::default()).unwrap();
        let plugin = runtime.compile(&bundle).unwrap();
        let backend: Arc<dyn PluginHostBackend> = Arc::new(NoopBackend);
        runtime.init(&plugin, backend.clone()).unwrap();
        let response = runtime
            .invoke_route(
                &plugin,
                "GET",
                "/ping?x=1",
                vec![("accept".into(), "text/plain".into())],
                Vec::new(),
                backend,
            )
            .unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"GET /ping?x=1");
        let payload = br#"{"event":"record.create","collection":"posts","record":{"title":"hi"}}"#;
        let hooked = runtime
            .invoke_hook(
                &plugin,
                "record.create",
                "posts",
                payload.to_vec(),
                Arc::new(NoopBackend),
            )
            .unwrap();
        assert_eq!(hooked, payload);
        runtime
            .invoke_cron(&plugin, "heartbeat", Arc::new(NoopBackend))
            .unwrap();
    }
}
