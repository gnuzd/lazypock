//! One size scale for buttons and inputs, taken from the HTML sample
//! (CSS px = NSH points, 1:1). Heights are fixed so a field and a button of the
//! same size line up whatever the font.
//!
//! HTML source of each step (rem = 16 px):
//!   XS 24  titlebar button, open pill   (4/10 padding, 0.74-0.75rem, 1px border)
//!   SM 28  search field, small button   (5-6/10 padding, 0.75-0.78rem, 1px border)
//!   MD 34  .app-input, .primary-btn     (8-9/11-14 padding, 0.85rem)  <- default
//!   LG 40  not in the HTML: MD scaled up by about 1.18
//!
//! Heights are computed from padding + border + an Inter line height of about
//! 1.21; measure `.app-input` and `.primary-btn` in the browser's devtools to
//! confirm 34 before relying on it.

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    /// Total height in points, border included.
    pub height: f32,
    /// Text size in points.
    pub text: f32,
    /// Space between an icon and a label.
    pub gap: f32,
    /// Side padding of a button (the HTML pads buttons wider than fields).
    pub button_px: f32,
    /// Side padding of an input.
    pub input_px: f32,
}

pub const XS: Metrics = Metrics {
    height: 24.0,
    text: 12.0,
    gap: 5.0,
    button_px: 10.0,
    input_px: 8.0,
};
pub const SM: Metrics = Metrics {
    height: 28.0,
    text: 12.5,
    gap: 6.0,
    button_px: 10.0,
    input_px: 10.0,
};
pub const MD: Metrics = Metrics {
    height: 34.0,
    text: 13.6,
    gap: 6.0,
    button_px: 14.0,
    input_px: 11.0,
};
pub const LG: Metrics = Metrics {
    height: 40.0,
    text: 15.0,
    gap: 8.0,
    button_px: 18.0,
    input_px: 14.0,
};
