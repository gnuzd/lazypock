use nsh_base::{Input, checkbox};
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;

use super::sizes::{self, Metrics};
use crate::theme::{ThemeRounded, theme};

pub trait InputExt: Sized {
    fn input(self) -> Self;
    /// Frameless, for a field that sits inside a row card of its own.
    fn input_bare(self) -> Self;
    fn input_primary(self) -> Self;

    fn input_xs(self) -> Self;
    fn input_sm(self) -> Self;
    fn input_md(self) -> Self;
    fn input_lg(self) -> Self;

    /// Height, side padding and text size of one step of `sizes`.
    fn input_size(self, metrics: Metrics) -> Self;
}

impl InputExt for Input {
    fn input(self) -> Self {
        look(self)
    }

    fn input_bare(self) -> Self {
        bare(self)
    }

    fn input_primary(self) -> Self {
        look(self).border_color(move || theme().primary).focus(|s| {
            s.border_color(move || theme().primary)
                .ring(px(3.0))
                .ring_color(move || theme().primary.opacity(0.15))
        })
    }

    // One scale shared with buttons (`sizes.rs`): height, padding and text
    // size move together, so a field and a button of the same size line up.
    fn input_size(self, m: Metrics) -> Self {
        look(self)
            .h(px(m.height))
            .px(px(m.input_px))
            .text_size(px(m.text))
    }

    fn input_xs(self) -> Self {
        self.input_size(sizes::XS)
    }
    fn input_sm(self) -> Self {
        self.input_size(sizes::SM)
    }
    fn input_md(self) -> Self {
        self.input_size(sizes::MD)
    }
    fn input_lg(self) -> Self {
        self.input_size(sizes::LG)
    }
}

// No frame: the row card around the field draws the only border.
fn bare(input: Input) -> Input {
    input
        .bg(|| color(transparent_black()))
        .text_color(move || theme().base_content)
        .placeholder_color(|| color(theme().muted_foreground))
        .caret_color(|| color(theme().primary))
        .rounded_field()
        .border_1()
        .border_color(|| color(transparent_black()))
        .focus(|s| s.border_color(move || theme().primary))
}

// The look every input has: background, text, border, focus ring. Kept in one
// place so a size (`input_md()`) alone still gets a bordered, focusable field.
fn look(input: Input) -> Input {
    input
        .bg(move || theme().base_100)
        .text_color(move || theme().base_content)
        .placeholder_color(|| color(theme().muted_foreground))
        .caret_color(|| color(theme().primary))
        .rounded_field()
        .border_1()
        .border_color(move || theme().input)
        .focus(|s| {
            s.border_color(move || theme().primary)
                .ring(px(3.0))
                .ring_color(move || theme().primary.opacity(0.15))
        })
}

/// A checkbox with a box, a check mark when on, and its label.
pub fn check(label: impl IntoReactive<SharedString>, checked: Signal<bool>) -> impl IntoElement {
    checkbox()
        .checked(checked)
        .on_change(move |next: &bool| checked.set(*next))
        .flex()
        .items_center()
        .gap_2()
        .text_sm()
        .indicator_style(|style| {
            style
                .size(px(16.0))
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(move || theme().input)
                .checked(|style| {
                    style
                        .bg(move || theme().primary)
                        .border_color(move || theme().primary)
                })
        })
        .indicator(when(
            move || checked.get(),
            move || {
                icon(Lucide::Check)
                    .size(px(11.0))
                    .text_color(move || theme().primary_content)
            },
        ))
        .child(text(label))
}
