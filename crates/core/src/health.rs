use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

fn registry() -> &'static Mutex<BTreeMap<&'static str, String>> {
    static REGISTRY: OnceLock<Mutex<BTreeMap<&'static str, String>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Record that `subsystem` cannot do its job, and why.
///
/// Called again on every retry, so the reason stays current rather than the
/// first failure being reported forever.
pub fn set_unavailable(subsystem: &'static str, reason: impl Into<String>) {
    if let Ok(mut map) = registry().lock() {
        map.insert(subsystem, reason.into());
    }
}

/// Record that `subsystem` is working again.
pub fn set_available(subsystem: &'static str) {
    if let Ok(mut map) = registry().lock() {
        map.remove(subsystem);
    }
}

/// Everything currently known to be unavailable, keyed by subsystem.
///
/// Empty is the healthy case.
pub fn unavailable() -> BTreeMap<&'static str, String> {
    registry().lock().map(|map| map.clone()).unwrap_or_default()
}
