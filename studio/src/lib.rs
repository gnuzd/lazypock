//! studio: the superuser console for lazypock servers.

mod api;
mod components;
mod screens;
mod state;
mod storage;
mod theme;

use nsh_core::prelude::*;

use crate::{
    components::toast::toaster,
    screens::{
        auth::auth, connect::connect, main::main, welcome::welcome,
    },
    state::{Route, session},
    theme::{Mode, apply, theme},
};

#[native_module("app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    let session = session();

    // Read the stored projects once, at start-up.
    effect(move || state::load_projects(session));

    // One place applies the theme, so switching it in Settings reaches every
    // screen without each one knowing about it.
    effect(move || {
        let name = session.with(|state| state.theme_name().to_owned());
        apply(&name, Mode::System).ok();
    });

    view()
        .flex_1()
        .w_full()
        .bg(move || theme().base_300)
        .text_color(move || theme().base_content)
        .child(when(move || session.with(|state| state.route) == Route::Welcome, welcome))
        .child(when(move || session.with(|state| state.route) == Route::Connect, connect))
        .child(when(move || session.with(|state| state.route) == Route::Auth, auth))
        .child(when(move || session.with(|state| state.route) == Route::Main, main))
        .child(toaster())
}