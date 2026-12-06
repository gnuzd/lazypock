use std::sync::Arc;

use lazypock_core::Config;
use lazypock_db::{Db, SchemaStore};
use lazypock_files::Files;

use crate::auth::Auth;

#[derive(Debug, Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub auth: Arc<Auth>,
    pub db: Db,
    /// Collections: read with `.get()` / `.cache().snapshot()`, change with `.create()` etc.
    pub schemas: SchemaStore,
    /// The bytes behind every `_files` row.
    pub files: Files,
}

impl AppState {
    pub fn new(config: Config, auth: Auth, db: Db, schemas: SchemaStore) -> Self {
        let files = Files::new(&config.files_dir);
        AppState {
            config: Arc::new(config),
            auth: Arc::new(auth),
            db,
            schemas,
            files,
        }
    }
}
