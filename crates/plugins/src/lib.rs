//! Wasmtime Component Model plugin runtime for Lazypock.
//!
//! Plugins are deny-by-default: every host capability is checked against the
//! plugin manifest before the host backend is called.

mod backend;
mod bundle;
mod manifest;
mod policy;
mod runtime;
mod secrets;
mod store;

pub use backend::DbPluginBackend;
pub use bundle::{
    MAX_BUNDLE_BYTES, MAX_WASM_BYTES, PluginBundle, TrustedKeys, sha256_hex, sign_bundle,
};
pub use manifest::{
    CollectionSpec, Cron, FieldSpec, Hook, HookEvent, NetworkInput, NetworkRule, Permissions,
    PluginManifest, Route, RouteAuth,
};
pub use policy::{HttpPolicy, ip_allowed};
pub use runtime::{
    CompiledPlugin, HostHttpRequest, HostHttpResponse, HttpResponse, PluginHostBackend,
    PluginRuntime, SandboxConfig,
};
pub use secrets::{SecretCipher, sanitize_log_message};
