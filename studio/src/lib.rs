//! studio: the superuser console for lazypock servers.

mod api;
mod device;
mod pages;
mod state;
mod storage;

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_longbridge::toaster;

use crate::{
    pages::{connect::connect, main::main, welcome::welcome},
    state::{Route, session},
};

#[native_module("app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app root: the route on screen and the toast outlet.
#[component]
pub fn App() -> impl IntoElement {
    let session = session();

    // Read the stored projects once, at start-up.
    effect(move || state::load_projects(session));

    view()
        .flex_1()
        .w_full()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(when(
            move || session.with(|state| state.route) == Route::Welcome,
            welcome,
        ))
        .child(when(
            move || session.with(|state| state.route) == Route::Connect,
            connect,
        ))
        .child(when(
            move || session.with(|state| state.route) == Route::Main,
            main,
        ))
        .child(toaster())
}
