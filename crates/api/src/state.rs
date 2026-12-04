use std::sync::Arc;

use lazypock_core::Config;

use crate::auth::Auth;

#[derive(Debug, Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub auth: Arc<Auth>,
}

impl AppState {
    pub fn new(config: Config, auth: Auth) -> Self {
        AppState {
            config: Arc::new(config),
            auth: Arc::new(auth),
        }
    }
}
