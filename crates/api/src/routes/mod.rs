pub mod files;
pub mod health;
pub mod records;

use crate::error::not_found;
use crate::state::AppState;
use axum::Router;
use tower_http::cors::CorsLayer;

/// Each module adds its routes through a `config` (see `health.rs`), so a new
/// group is a new file and one line here.
type Config = fn(Router<AppState>) -> Router<AppState>;
const CONFIGS: &[Config] = &[health::config, files::config, records::config];

pub fn router() -> Router<AppState> {
    CONFIGS
        .iter()
        .fold(Router::new(), |r, f| f(r))
        // shortcut: any origin may call the API, so the studio also works from its dev
        // server; auth is a bearer token, never a cookie. Tighten before a public deployment.
        .layer(CorsLayer::permissive())
        .fallback(not_found)
}
