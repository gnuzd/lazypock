use nsh_base::Input;
use nsh_core::prelude::*;

use crate::theme::{ThemeRounded, theme};

pub trait InputExt: Sized {
    fn input(self) -> Self;
    fn input_primary(self) -> Self;

    fn input_xs(self) -> Self;
    fn input_sm(self) -> Self;
    fn input_md(self) -> Self;
    fn input_lg(self) -> Self;
}

impl InputExt for Input {
    fn input(self) -> Self {
        self.bg(move || theme().base_100)
            .text_color(move || theme().base_content)
            .placeholder_color(|| color(theme().muted_foreground))
            .caret_color(|| color(theme().primary))
            .rounded_field()
            .border_1()
            .border_color(move || theme().input)
            .focus(|s| s.border_color(move || theme().ring))
            .input_md()
    }

    fn input_primary(self) -> Self {
        self.border_color(move || theme().primary)
            .focus(|s| s.border_color(move || theme().primary))
    }

    // One scale: height, padding and text size move together, so fields of
    // the same size line up and match buttons of that size.
    fn input_xs(self) -> Self {
        self.h_6().px_2().text_xs()
    }
    fn input_sm(self) -> Self {
        self.h_8().px_3().text_sm()
    }
    fn input_md(self) -> Self {
        self.h_9().px_4().text_base()
    }
    fn input_lg(self) -> Self {
        self.h_11().px_5().text_base()
    }
}
