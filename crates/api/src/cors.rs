//! Cross-origin requests, driven by the `cors_origins` setting.
//!
//! The allowlist is held in a swap cell rather than baked into a layer at
//! startup, so an edit takes effect on the next request instead of at the next
//! restart. `tower-http` keeps doing the mechanics (preflight, `Vary: Origin`,
//! echoing the origin); this module only answers "is this origin allowed".

use std::sync::Arc;

use arc_swap::ArcSwap;
use lazypock_core::Result;
use lazypock_db::{Db, settings};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

/// The entry that allows every origin.
const ANY: &str = "*";

/// The origins a browser page may call the API from.
///
/// Closed by default: a request that arrives before the settings load gets no
/// CORS headers, which is the same treatment as one from a disallowed origin.
#[derive(Clone, Debug, Default)]
pub struct Cors {
    origins: Arc<ArcSwap<Vec<String>>>,
}

impl Cors {
    /// Load the allowlist from settings. An absent row keeps `fallback`, the
    /// origins the server was configured with, so an existing deployment that
    /// never opens this tab does not lose its list.
    pub async fn load(&self, db: &Db, fallback: &[String]) -> Result<()> {
        let stored = settings::get(db, settings::CORS).await?;
        let origins = match stored.as_ref().and_then(|value| value.as_array()) {
            Some(list) => normalise(list.iter().filter_map(|entry| entry.as_str())),
            // A value that cannot be read as a list is not something to guess at.
            None if stored.is_some() => {
                tracing::warn!("`cors_origins` is not a list; no origin is allowed");
                Vec::new()
            }
            None => normalise(fallback.iter().map(String::as_str)),
        };
        tracing::info!(?origins, "loaded the CORS allowlist");
        self.replace(origins);
        Ok(())
    }

    /// Replace the allowlist, returning it as it was stored (trimmed, no trailing
    /// slash) so a caller can echo what the server actually kept.
    pub fn set(&self, origins: Vec<String>) -> Vec<String> {
        let list = normalise(origins.iter().map(String::as_str));
        self.replace(list.clone());
        list
    }

    pub fn origins(&self) -> Vec<String> {
        self.origins.load().as_ref().clone()
    }

    pub fn allows(&self, origin: &str) -> bool {
        allows_in(&self.origins.load(), origin)
    }

    /// The layer the router applies; `tower-http` echoes the origin back when the
    /// predicate says yes, which is what a client sending credentials needs.
    pub fn layer(&self) -> CorsLayer {
        let origins = Arc::clone(&self.origins);
        CorsLayer::new()
            .allow_origin(AllowOrigin::predicate(move |origin, _| {
                origin
                    .to_str()
                    .map(|origin| allows_in(&origins.load(), origin))
                    .unwrap_or(false)
            }))
            .allow_methods(Any)
            .allow_headers(Any)
    }

    fn replace(&self, origins: Vec<String>) {
        self.origins.store(Arc::new(origins));
    }
}

/// Trim what a browser never sends and drop the entries that say nothing.
fn normalise<'a>(origins: impl Iterator<Item = &'a str>) -> Vec<String> {
    origins
        .map(|origin| origin.trim().trim_end_matches('/'))
        .filter(|origin| !origin.is_empty())
        .map(str::to_string)
        .collect()
}

/// An origin is allowed when the list names it (`*` names everything). The port
/// and scheme count: `https://a.example` is not `http://a.example`.
fn allows_in(origins: &[String], origin: &str) -> bool {
    let candidate = origin.trim().trim_end_matches('/');
    !candidate.is_empty()
        && origins
            .iter()
            .any(|entry| entry == ANY || entry.eq_ignore_ascii_case(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cors(origins: &[&str]) -> Cors {
        let cors = Cors::default();
        cors.set(origins.iter().map(|origin| origin.to_string()).collect());
        cors
    }

    #[test]
    fn only_a_named_origin_is_allowed() {
        let cors = cors(&["https://app.example", "http://localhost:1420"]);
        assert!(cors.allows("https://app.example"));
        assert!(cors.allows("HTTPS://APP.EXAMPLE"));
        // A trailing slash is what a browser may add, and a different port or
        // scheme is a different origin.
        assert!(cors.allows("https://app.example/"));
        assert!(!cors.allows("https://app.example:8443"));
        assert!(!cors.allows("http://app.example"));
        assert!(!cors.allows("https://evil.example"));
        assert!(!cors.allows(""));
    }

    #[test]
    fn a_star_allows_anything() {
        let cors = cors(&["*"]);
        assert!(cors.allows("https://anything.example"));
    }

    #[test]
    fn entries_are_trimmed_and_empty_ones_dropped() {
        let cors = cors(&[" https://app.example/ ", "", "   "]);
        assert_eq!(cors.origins(), vec!["https://app.example".to_string()]);
        assert!(cors.allows("https://app.example"));
    }

    #[test]
    fn nothing_is_allowed_by_default() {
        let cors = Cors::default();
        assert!(cors.origins().is_empty());
        assert!(!cors.allows("https://app.example"));
    }
}
