//! What every screen reads: the project list, the connection being made, the
//! route, and this device's key.

use nsh_core::prelude::*;
use nsh_core::storage::Storage;
use nsh_core::time::unix_ms;

use crate::api::{ApiError, Conn, types::Health};
use crate::device::DeviceKey;
use crate::storage::{self, Project};
use crate::theme::DEFAULT_THEME;

/// Where this device's key is kept in app storage.
const DEVICE_KEY: &str = "device-key";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Welcome,
    Connect,
    Main,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Collections,
    Logs,
    Settings,
}

/// The panel of the Settings section the submenu has chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsPane {
    #[default]
    Project,
    Server,
    Device,
    Appearance,
}

impl SettingsPane {
    /// Every pane, in the order the submenu lists them.
    pub const ALL: [SettingsPane; 4] =
        [Self::Project, Self::Server, Self::Device, Self::Appearance];

    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Server => "Server",
            Self::Device => "This device",
            Self::Appearance => "Appearance",
        }
    }
}

/// How far a connection has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Asking the server who it is.
    #[default]
    Checking,
    /// Holding a device key: asking for a nonce and presenting the signature.
    Signing,
    /// No key for this server yet: enrolling with the setup token.
    Enroll,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    pub projects: Vec<Project>,
    pub loaded: bool,
    pub project: Option<Project>,
    pub route: Route,
    pub section: Section,
    /// The collection the Collections section shows; `None` means the first.
    pub collection: Option<String>,
    pub settings_pane: SettingsPane,
    pub step: Step,
    pub token: Option<String>,
    pub health: Option<Health>,
    /// This device's key, once it has one.
    pub device: Option<DeviceKey>,
    /// The last failure, shown where the user is standing.
    pub error: Option<String>,
    pub busy: bool,
    pub theme: String,
}

impl Session {
    /// The selected project's client, signed in once a token is held.
    pub fn conn(&self) -> Option<Conn> {
        let project = self.project.as_ref()?;
        let conn = Conn::new(project.url.trim());
        Some(match &self.token {
            Some(token) => conn.token(token.clone()),
            None => conn,
        })
    }

    /// Starts the connection to a project: health check, then the device's key.
    pub fn connect_to(&mut self, project: Project) {
        self.device = load_device();
        self.project = Some(project);
        self.route = Route::Connect;
        self.step = Step::Checking;
        self.token = None;
        self.health = None;
        self.error = None;
        self.busy = false;
    }

    pub fn theme_name(&self) -> &str {
        if self.theme.is_empty() {
            DEFAULT_THEME
        } else {
            &self.theme
        }
    }
}

pub fn session() -> Signal<Session> {
    global::<Session>()
}

/// Reads the stored projects once, at start-up.
pub fn load_projects(session: Signal<Session>) {
    if session.with_untracked(|state| state.loaded) {
        return;
    }
    let projects = storage::load();
    session.update(|state| {
        state.projects = projects;
        state.loaded = true;
    });
}

/// This device's key, if it has one.
pub fn load_device() -> Option<DeviceKey> {
    DeviceKey::from_json(&Storage::get_item(DEVICE_KEY)?).ok()
}

/// Keeps this device's key, so the next start does not ask for the token again.
pub fn save_device(key: &DeviceKey) -> Result<(), String> {
    Storage::set_item(DEVICE_KEY, key.to_json())
        .map_err(|_| "App storage is full, so the device key could not be saved.".to_string())
}

/// Forgets this device's key.
pub fn forget_device() {
    Storage::remove_item(DEVICE_KEY);
}

/// The server has forgotten this session. Sessions live in the server's memory
/// and last fifteen minutes, so a restart or a long pause loses them; the
/// device key is still good, so sign in again instead of showing a wall.
pub fn reauthenticate(session: Signal<Session>, error: &ApiError) -> bool {
    if !error.is_expired_session() {
        return false;
    }
    session.update(|state| {
        state.token = None;
        state.error = None;
        state.busy = true;
        state.step = Step::Checking;
        state.route = Route::Connect;
    });
    true
}

/// The wall clock in whole seconds, as the server takes it.
pub fn now_secs() -> u64 {
    (unix_ms() / 1000.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connected_session_carries_its_token() {
        let mut state = Session::default();
        assert!(state.conn().is_none(), "no project is no client");

        state.project = Some(Project {
            name: "Local".into(),
            url: "https://localhost:7700/".into(),
        });
        assert!(state.conn().is_some(), "a project is a client");

        state.token = Some("session".into());
        let conn = state.conn().unwrap();
        assert_eq!(
            conn.url("/admin/health"),
            "https://localhost:7700/admin/health"
        );
    }
}
