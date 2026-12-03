use nsh_base::ButtonElement;
use nsh_core::prelude::*;

use crate::theme::{ThemeRounded, theme};

pub trait ButtonExt: Sized {
    fn btn(self) -> Self;
    fn btn_primary(self) -> Self;

    fn btn_xs(self) -> Self;
    fn btn_sm(self) -> Self;
    fn btn_md(self) -> Self;
    fn btn_lg(self) -> Self;

    fn label(self, value: impl Into<SharedString>) -> Self;
}

impl ButtonExt for ButtonElement {
    fn btn(self) -> Self {
        self.flex()
            .items_center()
            .justify_center()
            .gap_2()
            .btn_md()
            .rounded_field()
    }

    fn btn_primary(self) -> Self {
        self.bg(move || theme().primary)
            .text_color(move || theme().primary_content)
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

    fn label(self, value: impl Into<SharedString>) -> Self {
        self.child(text(value.into()))
    }
}
