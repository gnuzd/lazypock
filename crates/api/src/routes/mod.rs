pub mod admin;
pub mod public;

use crate::error::not_found;
use crate::state::AppState;
use axum::Router;
use tower_http::cors::CorsLayer;

/// Each module adds its routes through a `config` (see `public/health.rs`), the
/// way the health route does, so a new group is a new file and one line here.
type Config = fn(Router<AppState>) -> Router<AppState>;
const CONFIGS: &[Config] = &[public::config, admin::config];

pub fn router() -> Router<AppState> {
    CONFIGS
        .iter()
        .fold(Router::new(), |r, f| f(r))
        // shortcut: any origin may call the API, so the studio also works from its dev
        // server; auth is a bearer token, never a cookie. Tighten before a public deployment.
        .layer(CorsLayer::permissive())
        .fallback(not_found)
}
