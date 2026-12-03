use nsh_core::storage::Storage;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
pub struct Project {
    name: String,
    url: String,
}

impl Project {
    fn list() -> Vec<Self> {
        Storage::get_item("projects")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn add(projects: &[Self]) {
        if let Ok(json) = serde_json::to_string(projects) {
            let _ = Storage::set_item("projects", json);
        }
    }
}
