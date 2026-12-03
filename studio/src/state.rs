//! What every screen reads: the project list, the connection being made, the
//! route.

use nsh_core::prelude::*;

use crate::{
    api::{proto::Health, Conn},
    storage::{self, Project},
    theme::DEFAULT_THEME,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Welcome,
    Connect,
    Auth,
    Main,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Collections,
    Logs,
    Settings,
}

#[derive(Clone, Default)]
pub struct Session {
    pub projects: Vec<Project>,
    pub loaded: bool,
    pub project: Option<Project>,
    pub route: Route,
    pub section: Section,
    pub token: Option<String>,
    pub health: Option<Health>,
    /// The last failure, shown where the user is standing.
    pub error: Option<String>,
    pub busy: bool,
    pub theme: String,
}

impl Session {
    /// The selected project's client, signed in once a token is held.
    pub fn conn(&self) -> Option<Conn> {
        let project = self.project.as_ref()?;
        Some(match &self.token {
            Some(token) => Conn::new(&project.url).token(token),
            None => Conn::new(&project.url),
        })
    }

    /// Starts the connection to a project: health check, then sign in.
    pub fn connect_to(&mut self, project: Project) {
        self.project = Some(project);
        self.route = Route::Connect;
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