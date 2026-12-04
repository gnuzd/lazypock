use nsh_base::ButtonElement;
use nsh_core::prelude::*;

use crate::theme::{ThemeRounded, theme};

pub trait ButtonExt: Sized {
    fn btn(self) -> Self;
    fn btn_primary(self) -> Self;
    fn btn_secondary(self) -> Self;

    fn btn_xs(self) -> Self;
    fn btn_sm(self) -> Self;
    fn btn_md(self) -> Self;
    fn btn_lg(self) -> Self;

    fn text(self, content: impl IntoReactive<SharedString>) -> Self;

    /// A button with no fill of its own: a navigation row, an icon tile.
    fn btn_ghost(self) -> Self;

    /// The row the section is showing: filled, and named so for screen readers.
    fn btn_active(self, active: impl IntoReactive<bool>) -> Self;
}

impl ButtonExt for ButtonElement {
    fn btn(self) -> Self {
        self.flex()
            .items_center()
            .justify_center()
            .gap_2()
            .btn_md()
            .active(|s| s.opacity(0.75).scale(0.98))
            .hover(|s| s.opacity(0.9))
            .disabled_style(|s| s.opacity(0.4))
            .rounded_field()
    }

    fn btn_primary(self) -> Self {
        self.bg(move || theme().primary)
            .text_color(move || theme().primary_content)
    }

    fn btn_secondary(self) -> Self {
        self.bg(move || theme().base_200)
            .text_color(move || theme().base_content)
            .border_1()
            .border_color(move || theme().border)
    }

    fn btn_xs(self) -> Self {
        self.px_2().py_1().rounded_md().text_xs()
    }
    fn btn_sm(self) -> Self {
        self.px_3().py_1().rounded_md().text_sm()
    }
    fn btn_md(self) -> Self {
        self.px_4().py_2().rounded_lg().text_base()
    }
    fn btn_lg(self) -> Self {
        self.px_5().py_3().rounded_xl().text_lg()
    }

    fn text(self, content: impl IntoReactive<SharedString>) -> Self {
        self.child(text(content))
    }

    fn btn_ghost(self) -> Self {
        self.flex()
            .items_center()
            .gap_2()
            .h_8()
            .px_2()
            .text_sm()
            .overflow_hidden()
            .cursor(Cursor::Pointer)
            .rounded_selector()
            .text_color(move || theme().muted_foreground)
            // A wash of the ink: it reads on either surface.
            .hover(|s| s.bg(move || theme().base_content.opacity(0.06)))
            .active(|s| s.opacity(0.75).scale(0.98))
            .disabled_style(|s| s.opacity(0.4))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
    }

    fn btn_active(self, active: impl IntoReactive<bool>) -> Self {
        let active = active.into_reactive();
        let ink = active.clone();
        self.selected(active.clone())
            .bg(move || {
                if active.get() {
                    theme().base_300
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .text_color(move || {
                if ink.get() {
                    theme().base_content
                } else {
                    theme().muted_foreground
                }
            })
    }
}
