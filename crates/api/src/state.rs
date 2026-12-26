use std::sync::Arc;

use lazypock_core::Config;
use lazypock_db::{Db, SchemaStore};
use lazypock_files::Files;

use crate::auth::limit::Limits;
use crate::cors::Cors;
use crate::device::Auth;
use crate::hooks::Hooks;
use crate::plugins::PluginManager;
use crate::realtime::Realtime;

#[derive(Debug, Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub auth: Arc<Auth>,
    pub db: Db,
    /// Collections: read with `.get()` / `.cache().snapshot()`, change with `.create()` etc.
    pub schemas: SchemaStore,
    /// The bytes behind every `_files` row.
    pub files: Files,
    /// In-memory attempt counters for sign-in and reset (per node).
    pub limits: Arc<Limits>,
    /// Fan-out for `/api/realtime`; one database listener feeds it (see `serve`).
    pub realtime: Realtime,
    /// Browser origins allowed to call the API; reloaded by `serve` and by a save.
    pub cors: Cors,
    /// The record-event hooks a write runs through; reloaded by `serve` and a deploy.
    pub hooks: Hooks,
    /// Rows the API records, for the Studio's live log view.
    pub log_feed: tokio::sync::broadcast::Sender<lazypock_db::logs::LogRow>,
    /// Sandboxed plugins and their admin/dynamic routes.
    pub plugins: PluginManager,
}

impl AppState {
    pub fn new(config: Config, auth: Auth, db: Db, schemas: SchemaStore) -> Self {
        let files = Files::new(&config.files_dir);
        crate::forward::install(config.auth.trusted_proxies.clone());
        let plugins = PluginManager::new(db.clone(), schemas.clone());
        AppState {
            config: Arc::new(config),
            auth: Arc::new(auth),
            db,
            schemas,
            files,
            limits: Arc::new(Limits::default()),
            realtime: Realtime::new(),
            cors: Cors::default(),
            hooks: Hooks::default(),
            log_feed: tokio::sync::broadcast::channel(256).0,
            plugins,
        }
    }
}
