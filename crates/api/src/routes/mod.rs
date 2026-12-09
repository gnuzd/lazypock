pub mod collections;
pub mod files;
pub mod health;
pub mod realtime;
pub mod records;

use crate::error::not_found;
use crate::state::AppState;
use axum::Router;
use axum::http::HeaderValue;
use tower_http::cors::{Any, CorsLayer};

/// Each module adds its routes through a `config` (see `health.rs`), so a new
/// group is a new file and one line here.
type Config = fn(Router<AppState>) -> Router<AppState>;
const CONFIGS: &[Config] = &[
    health::config,
    collections::config,
    files::config,
    records::config,
    realtime::config,
    crate::auth::config,
];

/// `config` is only needed for the CORS allowlist, so the layer can be built before
/// the router is given its state.
pub fn router(config: &lazypock_core::Config) -> Router<AppState> {
    let origins: Vec<HeaderValue> = config
        .auth
        .allowed_origins
        .iter()
        .filter_map(|origin| origin.parse().ok())
        .collect();

    CONFIGS
        .iter()
        .fold(Router::new(), |r, f| f(r))
        // Only a known origin may call the API from a browser, and credentials are not
        // granted cross-origin: the session cookie is same-site (`SameSite=Lax`), so a
        // page on another site can neither read it nor send it. The studio is a desktop
        // client with a bearer token and needs no origin at all.
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .fallback(not_found)
}
