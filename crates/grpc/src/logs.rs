use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::pb::LogEntry;

/// How many finished calls `WatchLogs` replays to a new subscriber.
const RECENT: usize = 200;
/// Live entries buffered per subscriber before it starts lagging.
const LIVE: usize = 256;

/// In-memory call log. The server is one process, so this needs no storage.
#[derive(Clone)]
pub struct Logs {
    recent: Arc<Mutex<VecDeque<LogEntry>>>,
    live: broadcast::Sender<LogEntry>,
}

impl Logs {
    pub fn new() -> Self {
        let (live, _) = broadcast::channel(LIVE);
        Logs {
            recent: Arc::new(Mutex::new(VecDeque::with_capacity(RECENT))),
            live,
        }
    }

    pub fn record(&self, entry: LogEntry) {
        {
            let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
            if recent.len() == RECENT {
                recent.pop_front();
            }
            recent.push_back(entry.clone());
        }
        // No subscribers is normal, not an error.
        let _ = self.live.send(entry);
    }

    pub fn recent(&self) -> Vec<LogEntry> {
        let recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        recent.iter().cloned().collect()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LogEntry> {
        self.live.subscribe()
    }
}

impl Default for Logs {
    fn default() -> Self {
        Self::new()
    }
}
