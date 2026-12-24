pub mod collections;
pub mod files;
pub mod health;
pub mod realtime;
pub mod records;

use crate::cors::Cors;
use crate::state::AppState;
use axum::Router;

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
    crate::plugins::config,
];

/// `cors` is passed in because the layer is built before the router is given its
/// state; the policy itself is shared, so a saved list applies to the next request.
pub fn router(cors: &Cors) -> Router<AppState> {
    CONFIGS
        .iter()
        .fold(Router::new(), |r, f| f(r))
        // Only a known origin may call the API from a browser, and credentials are not
        // granted cross-origin: the session cookie is same-site (`SameSite=Lax`), so a
        // page on another site can neither read it nor send it. The studio is a desktop
        // client with a bearer token and needs no origin at all.
        // Before any handler reads a header: only a trusted hop can name the client or
        // the scheme, so a forged header is replaced with the truth here.
        .layer(axum::middleware::from_fn(crate::forward::sanitize))
        .layer(cors.layer())
        .fallback(crate::plugins::dispatch)
}
