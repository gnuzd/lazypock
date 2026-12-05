use nsh_base::ButtonElement;
use nsh_core::prelude::*;

use super::sizes::{self, Metrics};
use crate::theme::{ThemeRounded, theme};

pub trait ButtonExt: Sized {
    fn btn(self) -> Self;
    fn btn_primary(self) -> Self;
    fn btn_secondary(self) -> Self;

    fn btn_xs(self) -> Self;
    fn btn_sm(self) -> Self;
    fn btn_md(self) -> Self;
    fn btn_lg(self) -> Self;

    /// Height, side padding, gap and text size of one step of `sizes`.
    /// Radius is left to the theme (`rounded_field`), so a size never
    /// overrides it.
    fn btn_size(self, metrics: Metrics) -> Self;

    /// The full width of the parent (the HTML's `.primary-btn`).
    fn btn_block(self) -> Self;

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

    // CHECK: `h`, `px` and `gap` take a length like `p(length)` does. If one
    // does not compile, the nearest Tailwind steps are: height 24 = h_6,
    // 28 = h_7, 34 = h_8 or h_9, 40 = h_10; padding 8/10/12/16 = px_2/..,
    // gap 4/8 = gap_1/gap_2.
    fn btn_size(self, m: Metrics) -> Self {
        self.h(px(m.height))
            .px(px(m.button_px))
            .gap(px(m.gap))
            .text_size(px(m.text))
    }

    fn btn_block(self) -> Self {
        self.w_full()
    }

    fn btn_xs(self) -> Self {
        self.btn_size(sizes::XS)
    }
    fn btn_sm(self) -> Self {
        self.btn_size(sizes::SM)
    }
    fn btn_md(self) -> Self {
        self.btn_size(sizes::MD)
    }
    fn btn_lg(self) -> Self {
        self.btn_size(sizes::LG)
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
