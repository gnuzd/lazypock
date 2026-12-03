//! The app's Rust UI: its root component, which `nsh run`, `nsh package`
//! and `cargo run` mount.

mod components;
mod storage;
mod theme;

use nsh_base::button;
use nsh_core::prelude::*;

use crate::{
    components::{
        button::ButtonExt,
        toast::{failure, success, toaster},
    },
    theme::{DEFAULT_THEME, Mode, theme},
};

/// The app's UI set (`nsh.json` `"rust"`): what a TSX entry may import from
/// `app/native` (`README.md`, "Adding a TSX entry").
#[native_module("app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The application's root component.
#[component]
pub fn App() -> impl IntoElement {
    let count = signal(0_u32);
    let theme_name = signal(DEFAULT_THEME);

    // Once per mount: applying on every render re-parses the theme and
    // defeats the `theme()` cache (`set_tokens` churns the tokens' Arc).
    effect(|| {
        theme::apply(DEFAULT_THEME, Mode::System).ok();
    });

    view()
        .bg(move || theme().base_300)
        .text_color(move || theme().base_content)
        .flex_1()
        .child(
            view().flex_1().p_safe_area().child(
                view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .label(move || format!("Count: {}", count.get()))
                    .child(
                        button()
                            .btn()
                            .btn_primary()
                            .text("Count")
                            .on_press(move || count.update(|val| *val += 1)),
                    )
                    .child(
                        button()
                            .btn()
                            .btn_primary()
                            .btn_sm()
                            .text(move || format!("Theme: {}", theme_name.get()))
                            .on_press(move || {
                                let names: Vec<&'static str> = theme::names().collect();
                                let i = names
                                    .iter()
                                    .position(|n| *n == theme_name.get())
                                    .unwrap_or(0);
                                let next = names[(i + 1) % names.len()];
                                if theme::apply(next, Mode::System).is_ok() {
                                    theme_name.set(next);
                                }
                            }),
                    )
                    .child(
                        button()
                            .btn()
                            .btn_primary()
                            .text("Toast")
                            .on_press(|| success("Copied")),
                    )
                    .child(
                        button()
                            .btn()
                            .btn_primary()
                            .text("Fail")
                            .on_press(|| failure("Copy failed", "The clipboard is busy. Try again.")),
                    ),
            ),
        )
        // The toasts: its own overlay, transparent to touches, so the
        // buttons under it stay clickable.
        .child(toaster())
}
