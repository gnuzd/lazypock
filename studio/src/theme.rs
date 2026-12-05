//! Theme for an NSH app written in Rust, daisyUI style, read like NSH's own:
//!
//! ```ignore
//! use crate::theme::{self, theme, Mode, ThemeRounded};
//!
//!     view()
//!         .flex_1()
//!         .bg(move || theme().base_100)
//!         .rounded_box()
//!         .child(view().bg(move || theme().success).rounded_field()
//!             .child(text("Saved").text_color(move || theme().success_content)))
//!
//!     theme::apply("forest", Mode::Dark).ok();
//! ```
//!
//! * `theme()` replaces `nsh_base::theme()`. It has the app's own tokens as
//!   fields (`base_100`, `success`, `radius_box`, ...) and derefs to
//!   `nsh_base::Theme`, so NSH's own tokens still work through it
//!   (`theme().muted_foreground`). It is cached: built again only when NSH's
//!   theme changes.
//! * daisyUI's radii: `radius_box` (cards, modals), `radius_selector`
//!   (checkboxes, toggles, badges), `radius_field` (buttons, inputs), in
//!   points, with `rounded_box()`, `rounded_selector()`, `rounded_field()`.
//! * Named themes (graphite, forest, ocean, ...), one JSON file each in the
//!   shadcn `cssVars` format, each with a `light` and a `dark` palette. Theme
//!   and mode are chosen independently: `apply("forest", Mode::Dark)`.
//!   `Mode::System` follows the OS appearance.
//!
//! Only reads made inside a closure (`move || theme().x`) follow `apply`.
//! A value read once (`.bg(theme().x)`), a `const AdaptiveColor` or a
//! Tailwind `dark:` class does not.
//!
//! Add a token: one line in `app_theme!` below and its key in every JSON
//! file (colors in `light` and `dark`, lengths in `theme`). `cargo test`
//! reports files that lack it.

use std::cell::RefCell;
use std::ops::Deref;
use std::sync::Arc;

use nsh_base::Theme;
use nsh_core::element::{AdaptiveColor, Styled, Tokens, rgb, set_tokens};
use nsh_core::geometry::px;
use serde_json::{Map, Value, json};

/// The app's themes: name and file. To add one, create `themes/<name>.json`
/// (copy another, change the colors) and add a line here.
pub const THEMES: &[(&str, &str)] = &[
    ("graphite", include_str!("../themes/graphite.json")),
    ("forest", include_str!("../themes/forest.json")),
    ("ocean", include_str!("../themes/ocean.json")),
];

/// The theme to start with (the one `nsh.json` "theme" also holds).
pub const DEFAULT_THEME: &str = "graphite";

/// The app's tokens: `CONST / field = "json-key"`, and for lengths a default
/// (points) used when a theme lacks the key.
///
/// Generates `tok::CONST` (the key), `tok::REQUIRED` and
/// `tok::REQUIRED_LENGTHS`, and the fields of `AppTheme`.
macro_rules! app_theme {
    (
        colors { $($ck:ident / $cf:ident = $cn:literal;)* }
        lengths { $($lk:ident / $lf:ident = $ln:literal, $ld:expr;)* }
    ) => {
        /// Token keys, so a typo is a compile error.
        pub mod tok {
            $(pub const $ck: &str = $cn;)*
            $(pub const $lk: &str = $ln;)*
            /// NSH's own radius token (its shadcn components use it).
            pub const RADIUS: &str = "radius";
            /// Color keys a theme file must define, in `light` and `dark`.
            pub const REQUIRED: &[&str] = &[$($cn),*];
            /// Length keys a theme file must define, under `theme`.
            pub const REQUIRED_LENGTHS: &[&str] = &[$($ln),*];
        }

        /// What `theme()` answers: the app's tokens as fields, and NSH's own
        /// theme behind `Deref`.
        #[derive(Clone)]
        pub struct AppTheme {
            base: Arc<Theme>,
            $(pub $cf: AdaptiveColor,)*
            $(pub $lf: f32,)*
        }

        impl AppTheme {
            fn build(base: Arc<Theme>) -> AppTheme {
                AppTheme {
                    $($cf: color_of(&base, tok::$ck),)*
                    $($lf: length_of(&base, tok::$lk, $ld),)*
                    base,
                }
            }
        }
    };
}

app_theme! {
    colors {
        BASE_100 / base_100 = "base-100";
        BASE_200 / base_200 = "base-200";
        BASE_300 / base_300 = "base-300";
        BASE_CONTENT / base_content = "base-content";
        PRIMARY / primary = "primary";
        PRIMARY_CONTENT / primary_content = "primary-content";
        SUCCESS / success = "success";
        SUCCESS_CONTENT / success_content = "success-content";
        WARNING / warning = "warning";
        WARNING_CONTENT / warning_content = "warning-content";
        ERROR / error = "error";
        ERROR_CONTENT / error_content = "error-content";
        INFO / info = "info";
        INFO_CONTENT / info_content = "info-content";
    }
    lengths {
        RADIUS_BOX / radius_box = "radius-box", 12.0;
        RADIUS_SELECTOR / radius_selector = "radius-selector", 8.0;
        RADIUS_FIELD / radius_field = "radius-field", 8.0;
    }
}

impl Deref for AppTheme {
    type Target = Theme;
    fn deref(&self) -> &Theme {
        &self.base
    }
}

/// A token's color; one the theme lacks is magenta, so a gap is easy to see.
fn color_of(base: &Theme, key: &str) -> AdaptiveColor {
    base.color(key).unwrap_or_else(|| {
        let magenta = rgb(0xff00ff).to_hsla();
        AdaptiveColor {
            light: magenta,
            dark: magenta,
        }
    })
}

/// A token's length in points, or `default`.
fn length_of(base: &Theme, key: &str, default: f32) -> f32 {
    base.number(key).unwrap_or(default)
}

thread_local! {
    static CACHE: RefCell<Option<AppTheme>> = const { RefCell::new(None) };
}

/// The theme in force. Read it inside a closure to follow changes.
///
/// `nsh_base::theme()` is the reactive read (it makes the closure re-run when
/// the theme changes) and hands out the same `Arc` while the theme is the
/// same, so the struct is rebuilt only when that `Arc` changes. If NSH ever
/// hands out a new `Arc` on every call, this still works, only uncached.
pub fn theme() -> AppTheme {
    let base = nsh_base::theme();
    CACHE.with(|cache| {
        if let Some(cached) = cache.borrow().as_ref() {
            if Arc::ptr_eq(&cached.base, &base) {
                return cached.clone();
            }
        }
        let built = AppTheme::build(base);
        *cache.borrow_mut() = Some(built.clone());
        built
    })
}

/// daisyUI's `rounded-box`, `rounded-selector`, `rounded-field`. Each reads
/// its radius in a closure, so it follows `apply`.
pub trait ThemeRounded: Styled + Sized {
    fn rounded_box(self) -> Self {
        self.rounded(move || px(theme().radius_box))
    }
    fn rounded_selector(self) -> Self {
        self.rounded(move || px(theme().radius_selector))
    }
    fn rounded_field(self) -> Self {
        self.rounded(move || px(theme().radius_field))
    }
}

impl<T: Styled + Sized> ThemeRounded for T {}

/// Which palette of the theme shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Follow the OS appearance.
    #[default]
    System,
    Light,
    Dark,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::System, Mode::Light, Mode::Dark];

    /// For menus and for saving the choice.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        Self::ALL.into_iter().find(|m| m.as_str() == s)
    }
}

/// The names of the themes, for a picker.
pub fn names() -> impl Iterator<Item = &'static str> {
    THEMES.iter().map(|(name, _)| *name)
}

/// Puts `name` in force in `mode`. Everything read in a closure updates on
/// the next frame. Unknown theme or an unreadable file: an error, and the
/// current theme stays.
pub fn apply(name: &str, mode: Mode) -> Result<(), String> {
    let json = theme_json(name, mode)?;
    // Lenient parsing keeps what it can read; a theme that is partly
    // unreadable is an error here, not a silent half-theme.
    let (parsed, ignored) =
        Theme::from_json_lenient(&json).map_err(|e| format!("theme `{name}`: {e}"))?;
    if !ignored.is_empty() {
        return Err(format!("theme `{name}`: {}", ignored.join("; ")));
    }
    // `set_tokens` is generic, so the target type of `into` must be named.
    let tokens: Tokens = parsed.into();
    set_tokens(tokens);
    Ok(())
}

/// The file of a theme, for `mode`.
fn theme_json(name: &str, mode: Mode) -> Result<String, String> {
    let (_, src) = THEMES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or_else(|| format!("unknown theme `{name}`"))?;
    flatten(src, mode).map_err(|e| format!("theme `{name}`: {e}"))
}

/// `System` keeps the file as it is (light and dark, the OS decides). Light
/// and Dark merge the shared `theme` tokens with that palette and put all of
/// it under `theme`, which holds for both appearances, so the OS no longer
/// matters.
fn flatten(src: &str, mode: Mode) -> Result<String, String> {
    if mode == Mode::System {
        return Ok(src.to_owned());
    }
    let doc: Value = serde_json::from_str(src).map_err(|e| e.to_string())?;
    let vars = doc.get("cssVars").ok_or("missing `cssVars`")?;

    let mut flat: Map<String, Value> = vars
        .get("theme")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let key = if mode == Mode::Dark { "dark" } else { "light" };
    if let Some(palette) = vars.get(key).and_then(Value::as_object) {
        flat.extend(palette.clone());
    }
    Ok(json!({ "cssVars": { "theme": flat } }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens_of(json: &str, group: &str) -> Map<String, Value> {
        let doc: Value = serde_json::from_str(json).expect("valid JSON");
        doc["cssVars"][group]
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn default_theme_exists() {
        assert!(names().any(|n| n == DEFAULT_THEME));
    }

    /// A theme replaces the previous one, so a missing token is an unset
    /// color. Catch that here.
    #[test]
    fn every_theme_defines_every_token() {
        for (name, src) in THEMES {
            for group in ["light", "dark"] {
                let palette = tokens_of(src, group);
                for token in tok::REQUIRED {
                    assert!(
                        palette.contains_key(*token),
                        "theme `{name}`: `{token}` missing in `{group}`"
                    );
                }
            }
            let shared = tokens_of(src, "theme");
            for token in tok::REQUIRED_LENGTHS.iter().chain([&tok::RADIUS]) {
                assert!(
                    shared.contains_key(*token),
                    "theme `{name}`: `{token}` missing in `theme`"
                );
            }
        }
    }

    /// The forced mode must take that palette's values, not just all the
    /// keys (a swapped `light`/`dark` passes a presence check).
    #[test]
    fn forced_mode_picks_that_palette() {
        for (name, src) in THEMES {
            let light = tokens_of(&flatten(src, Mode::Light).unwrap(), "theme");
            let dark = tokens_of(&flatten(src, Mode::Dark).unwrap(), "theme");
            let src_light = tokens_of(src, "light");
            let src_dark = tokens_of(src, "dark");
            assert_eq!(
                light[tok::BASE_100],
                src_light[tok::BASE_100],
                "`{name}` light"
            );
            assert_eq!(
                dark[tok::BASE_100],
                src_dark[tok::BASE_100],
                "`{name}` dark"
            );
            assert_ne!(
                src_light[tok::BASE_100],
                src_dark[tok::BASE_100],
                "`{name}`: both palettes have the same base-100"
            );
        }
    }

    #[test]
    fn forced_modes_hold_the_whole_palette() {
        for name in names() {
            for (mode, group) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
                let json = theme_json(name, mode).unwrap();
                let flat = tokens_of(&json, "theme");
                for token in tok::REQUIRED
                    .iter()
                    .chain(tok::REQUIRED_LENGTHS)
                    .chain([&tok::RADIUS])
                {
                    assert!(
                        flat.contains_key(*token),
                        "`{name}` {group}: `{token}` missing"
                    );
                }
                assert!(tokens_of(&json, "light").is_empty());
                assert!(tokens_of(&json, "dark").is_empty());
            }
        }
    }

    /// `apply` rejects a partly unreadable theme, so every theme must parse
    /// with nothing ignored, in every mode.
    #[test]
    fn every_theme_loads_in_every_mode() {
        for name in names() {
            for mode in Mode::ALL {
                let json = theme_json(name, mode).unwrap();
                let (_theme, ignored) = Theme::from_json_lenient(&json)
                    .unwrap_or_else(|e| panic!("`{name}` {mode:?}: {e}"));
                assert!(ignored.is_empty(), "`{name}` {mode:?}: {ignored:?}");
            }
        }
    }

    #[test]
    fn unknown_theme_is_an_error() {
        assert!(apply("nope", Mode::System).is_err());
    }

    #[test]
    fn mode_names_round_trip() {
        for mode in Mode::ALL {
            assert_eq!(Mode::parse(mode.as_str()), Some(mode));
        }
    }
}
