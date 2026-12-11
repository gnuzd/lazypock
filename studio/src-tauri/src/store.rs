//! Files the app owns: projects, one device key per project URL, and the
//! in-memory sessions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::device::DeviceKey;

/// Session tokens are renewed this many seconds before the server expires them.
const RENEW_MARGIN: u64 = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub public_key: String,
}

#[derive(Clone)]
struct Session {
    token: String,
    expires_at: u64,
}

pub struct Client {
    dir: PathBuf,
    sessions: Mutex<HashMap<String, Session>>,
    /// The project the UI is showing; the `lz://` handler has no other way to know.
    current: Mutex<Option<String>>,
}

impl Client {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Client {
            dir,
            sessions: Mutex::new(HashMap::new()),
            current: Mutex::new(None),
        }
    }

    pub fn projects(&self) -> Result<Vec<Project>, String> {
        let file: ProjectFile = read_json(&self.dir.join("projects.json"))?;
        Ok(file.projects)
    }

    /// Adds a project, or updates the name of one with the same URL.
    pub fn save_project(&self, name: &str, url: &str) -> Result<Vec<Project>, String> {
        let mut projects = self.projects()?;
        match projects.iter_mut().find(|p| p.url == url) {
            Some(project) => project.name = name.to_owned(),
            None => projects.push(Project {
                name: name.to_owned(),
                url: url.to_owned(),
            }),
        }
        write_json(
            &self.dir.join("projects.json"),
            &ProjectFile {
                projects: projects.clone(),
            },
        )?;
        Ok(projects)
    }

    pub fn remove_project(&self, url: &str) -> Result<Vec<Project>, String> {
        let mut projects = self.projects()?;
        projects.retain(|p| p.url != url);
        write_json(
            &self.dir.join("projects.json"),
            &ProjectFile {
                projects: projects.clone(),
            },
        )?;
        self.forget_device(url)?;
        self.clear_session(url);
        Ok(projects)
    }

    pub fn device(&self, url: &str) -> Result<Option<DeviceKey>, String> {
        let file: DeviceFile = read_json(&self.dir.join("devices.json"))?;
        Ok(file.devices.get(url).cloned())
    }

    pub fn save_device(&self, url: &str, key: &DeviceKey) -> Result<(), String> {
        let mut file: DeviceFile = read_json(&self.dir.join("devices.json"))?;
        file.devices.insert(url.to_owned(), key.clone());
        write_json(&self.dir.join("devices.json"), &file)
    }

    pub fn forget_device(&self, url: &str) -> Result<(), String> {
        let mut file: DeviceFile = read_json(&self.dir.join("devices.json"))?;
        if file.devices.remove(url).is_some() {
            write_json(&self.dir.join("devices.json"), &file)?;
        }
        Ok(())
    }

    pub fn token(&self, url: &str) -> Option<String> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let session = sessions.get(url)?;
        if now_secs() + RENEW_MARGIN >= session.expires_at {
            sessions.remove(url);
            return None;
        }
        Some(session.token.clone())
    }

    pub fn open_project(&self, url: &str) {
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = Some(url.to_owned());
    }

    pub fn current_project(&self) -> Option<String> {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn store_session(&self, url: &str, token: String, expires_at: u64) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.insert(url.to_owned(), Session { token, expires_at });
    }

    pub fn clear_session(&self, url: &str) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.remove(url);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct ProjectFile {
    #[serde(default)]
    projects: Vec<Project>,
}

#[derive(Default, Serialize, Deserialize)]
struct DeviceFile {
    #[serde(default)]
    devices: HashMap<String, DeviceKey>,
}

fn read_json<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("{} is not valid JSON: {e}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(format!("cannot read {}: {err}", path.display())),
    }
}

/// Write beside the target, then rename, so a crash never leaves half a file.
/// The key files hold secrets, so they are readable only by the user.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text).map_err(|e| format!("cannot write {}: {e}", temp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot protect {}: {e}", temp.display()))?;
    }
    std::fs::rename(&temp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// `127.0.0.1:7700` → `http://127.0.0.1:7700`; trailing slashes go away so the
/// URL signed at sign-in and the URL dialled are always the same string.
pub fn normalize_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err("Enter the project's server URL.".to_owned());
    }
    if let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    {
        if rest.is_empty() {
            return Err("Enter the project's server URL.".to_owned());
        }
        return Ok(url.to_owned());
    }
    Ok(format!("http://{url}"))
}

pub fn signed_message(nonce: &str, url: &str, timestamp: u64) -> String {
    format!("{nonce}\n{url}\n{timestamp}")
}
