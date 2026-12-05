//! The projects the user added, kept in app storage.

use nsh_core::storage::Storage;
use serde::{Deserialize, Serialize};

/// A lazypock server as the user entered it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    /// The admin endpoint, `https://host:port`, or `demo:` for the sample.
    pub url: String,
}

const KEY: &str = "projects";

pub fn load() -> Vec<Project> {
    Storage::get_item(KEY)
        .and_then(|saved| serde_json::from_str(&saved).ok())
        .unwrap_or_default()
}

pub fn save(projects: &[Project]) -> Result<(), String> {
    let json = serde_json::to_string(projects).map_err(|error| error.to_string())?;
    Storage::set_item(KEY, json).map_err(|_| "The project list could not be written.".to_owned())
}
