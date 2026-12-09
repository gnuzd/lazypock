//! Realtime change fan-out.
//!
//! The database trigger writes `_rt_log` and publishes a small JSON payload on
//! `lazypock_rt`. One dedicated connection per node listens; every SSE
//! subscriber gets a local broadcast receiver. The payload names the connection
//! that caused the change, so a device can ignore its own writes while its other
//! devices receive them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use tokio::sync::broadcast;

use lazypock_db::Db;

/// Events a slow subscriber may fall behind before it is disconnected.
const CAPACITY: usize = 256;

/// The trigger payload; short keys keep `pg_notify` under its 8 kB limit.
#[derive(Clone, Debug, Deserialize)]
pub struct Change {
    #[serde(rename = "i")]
    pub id: i64,
    #[serde(rename = "c")]
    pub collection: String,
    #[serde(rename = "op")]
    pub op: String,
    #[serde(rename = "id")]
    pub record_id: String,
    #[serde(rename = "o", default)]
    pub origin: Option<String>,
    /// The row after the change (before it, for a delete). Omitted when it
    /// would push the notification past Postgres's payload limit.
    #[serde(rename = "r", default)]
    pub record: Option<serde_json::Value>,
}

#[derive(Clone, Debug)]
pub struct Realtime {
    tx: broadcast::Sender<Change>,
    enabled: Arc<AtomicBool>,
}

impl Default for Realtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Realtime {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(CAPACITY);
        Realtime {
            tx,
            enabled: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.tx.subscribe()
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// The local node's view of the Studio setting; new connections read the
    /// database so a change takes effect on every node.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn publish(&self, change: Change) {
        // No subscribers is normal, not an error.
        let _ = self.tx.send(change);
    }

    /// Listen until the process exits, reconnecting if Postgres drops the
    /// dedicated session.
    pub async fn listen(self, db: Db) {
        loop {
            let result = db
                .listen(|payload| match serde_json::from_str::<Change>(payload) {
                    Ok(change) => self.publish(change),
                    Err(error) => {
                        tracing::debug!(%error, "ignoring an unknown realtime payload")
                    }
                })
                .await;
            match result {
                Ok(()) => tracing::warn!("realtime listen stream ended; reconnecting"),
                Err(error) => tracing::warn!(%error, "could not listen for realtime changes"),
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

/// Whether one subscriber wants this change.
///
/// The writer's own connection is excluded; a change with no origin (Studio,
/// SQL, an old client) goes to everyone. `collections` is the optional
/// subscription filter.
pub fn interested(
    change: &Change,
    connection_id: &str,
    collections: Option<&std::collections::HashSet<String>>,
) -> bool {
    if !connection_id.is_empty() && change.origin.as_deref() == Some(connection_id) {
        return false;
    }
    collections.is_none_or(|names| names.contains(&change.collection))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(origin: Option<&str>, collection: &str) -> Change {
        Change {
            id: 7,
            collection: collection.to_string(),
            op: "create".into(),
            record_id: "r1".into(),
            origin: origin.map(str::to_string),
            record: None,
        }
    }

    #[test]
    fn the_writing_connection_is_skipped_but_its_other_devices_are_not() {
        let own = change(Some("device-a"), "posts");
        assert!(!interested(&own, "device-a", None));
        assert!(interested(&own, "device-b", None));
        assert!(interested(&change(None, "posts"), "device-a", None));
    }

    #[test]
    fn a_subscription_filter_limits_collections() {
        let names = ["posts".to_string()].into_iter().collect();
        assert!(interested(&change(None, "posts"), "x", Some(&names)));
        assert!(!interested(&change(None, "notes"), "x", Some(&names)));
    }
}
