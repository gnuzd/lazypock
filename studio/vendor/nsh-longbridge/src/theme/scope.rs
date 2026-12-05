//! Theme scopes: other token values (and a forced appearance) for the
//! library's components in one subtree, provided by `ThemeScope` (a view)
//! or by `provide_theme_scope` (in a component's body, without one).

use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

use nsh_core::{
    JsonValue,
    element::{IntoProp, JsHost, JsIn, JsOwned, PropError, Reactive, TsTypes},
    prelude::*,
};

use super::{
    resolve::{Theme, parse_color},
    semantic::{BACKGROUND, FOREGROUND},
};

/// The appearance a `ThemeScope` forces on the library's components in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PropEnum)]
pub enum ThemeAppearance {
    /// The light values of every color.
    Light,
    /// The dark values of every color.
    Dark,
}

/// The token values of a scope (`ThemeScope`, [`provide_theme_scope`]), by
/// name: a CSS color (`"#2563eb"`, `"oklch(0.55 0.2 260)"`), a length
/// (`"0px"`, `"0.5rem"`, `12`), a number (`0.5`, `"150ms"`), or a color per
/// appearance (`{ light, dark }`). A value that is none of these is ignored
/// and logged.
///
/// It is parsed once, when first read, and its clones share that parse: a
/// table every instance of a component reads (a `static`, a value made
/// once) costs one parse however many instances there are.
#[derive(Debug, Clone, Default)]
pub struct ScopeTokens(Arc<TokensInner>);

#[derive(Debug, Clone, Default)]
struct TokensInner {
    json: JsonValue,
    /// The values parsed, as a scope with no parent: made at the first
    /// read, shared by the clones.
    parsed: OnceLock<Arc<Scoped>>,
}

/// The same values (a clone, or a table written alike).
impl PartialEq for ScopeTokens {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.json == other.0.json
    }
}

impl ScopeTokens {
    /// No values.
    pub fn new() -> Self {
        Self::of(JsonValue::Object(Default::default()))
    }

    fn of(json: JsonValue) -> Self {
        Self(Arc::new(TokensInner {
            json,
            parsed: OnceLock::new(),
        }))
    }

    /// With `name` set to `value` (any CSS value a scope takes).
    pub fn set(mut self, name: &str, value: impl Into<JsonValue>) -> Self {
        let inner = Arc::make_mut(&mut self.0);
        inner.parsed = OnceLock::new();
        if !inner.json.is_object() {
            inner.json = JsonValue::Object(Default::default());
        }
        if let JsonValue::Object(map) = &mut inner.json {
            map.insert(name.to_owned(), value.into());
        }
        self
    }

    /// With `name` set to one color per appearance.
    pub fn set_light_dark(self, name: &str, light: &str, dark: &str) -> Self {
        let mut pair = serde_json_map();
        pair.insert("light".into(), light.into());
        pair.insert("dark".into(), dark.into());
        self.set(name, JsonValue::Object(pair))
    }

    /// The values as a scope with no parent, parsed at the first call.
    fn parsed(&self) -> &Arc<Scoped> {
        self.0.parsed.get_or_init(|| {
            Arc::new(Scoped {
                layer: Arc::new(Layer::parse(&self.0.json)),
                parent: None,
                appearance: None,
            })
        })
    }
}

fn serde_json_map() -> serde_json::Map<String, JsonValue> {
    Default::default()
}

impl JsValue for ScopeTokens {
    fn ts_type(_types: &mut TsTypes) -> String {
        "Record<string, string | number | { light: string; dark: string }>".into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        JsonValue::from_js(value).map(Self::of)
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        self.0.json.to_js(host)
    }
}

/// One scope's own values, parsed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Layer {
    colors: HashMap<Box<str>, AdaptiveColor>,
    numbers: HashMap<Box<str>, f32>,
}

impl Layer {
    fn parse(tokens: &JsonValue) -> Layer {
        let mut out = Layer::default();
        if let JsonValue::Object(map) = tokens {
            for (name, value) in map {
                match parse_value(value) {
                    Some(Value::Color(c)) => out.set_color(name, c),
                    Some(Value::Number(n)) => {
                        out.colors.remove(name.as_str());
                        out.numbers.insert(name.as_str().into(), n);
                    }
                    None => log::warn!(
                        "nsh-longbridge: scope token `{name}`: {value} is no color, length or number, ignored"
                    ),
                }
            }
        } else if !tokens.is_null() {
            log::warn!("nsh-longbridge: a scope's tokens are no object, ignored");
        }
        out
    }

    fn set_color(&mut self, name: &str, color: AdaptiveColor) {
        self.numbers.remove(name);
        self.colors.insert(name.into(), color);
    }

    fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.numbers.is_empty()
    }
}

/// A scope: its own values over its parent's. A node of a chain, so a
/// scope made over another shares both (an instance's scope over a shared
/// table is one small node, nothing copied).
#[derive(Debug, Clone, Default)]
pub(crate) struct Scoped {
    layer: Arc<Layer>,
    parent: Option<Arc<Scoped>>,
    /// The appearance it forces: its own, else its parent's.
    pub(crate) appearance: Option<ThemeAppearance>,
}

/// The same values (compared by pointer first: a memo's new chain is
/// mostly the old one's nodes).
impl PartialEq for Scoped {
    fn eq(&self, other: &Self) -> bool {
        let same_parent = match (&self.parent, &other.parent) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        self.appearance == other.appearance
            && (Arc::ptr_eq(&self.layer, &other.layer) || self.layer == other.layer)
            && same_parent
    }
}

impl Scoped {
    /// The nodes from this one out.
    fn chain(&self) -> impl Iterator<Item = &Scoped> {
        std::iter::successors(Some(self), |s| s.parent.as_deref())
    }

    /// Whether it changes no token (it may still force an appearance).
    pub(crate) fn is_empty(&self) -> bool {
        self.chain().all(|s| s.layer.is_empty())
    }

    /// The color `name` the nearest scope that sets it gives (none where
    /// that scope sets it as a number).
    pub(crate) fn color(&self, name: &str) -> Option<AdaptiveColor> {
        self.chain().find_map(|s| {
            s.layer
                .colors
                .get(name)
                .map(|c| Some(*c))
                .or_else(|| s.layer.numbers.contains_key(name).then_some(None))
        })?
    }

    /// The number `name` the nearest scope that sets it gives (none where
    /// that scope sets it as a color).
    pub(crate) fn number(&self, name: &str) -> Option<f32> {
        self.chain().find_map(|s| {
            s.layer
                .numbers
                .get(name)
                .map(|n| Some(*n))
                .or_else(|| s.layer.colors.contains_key(name).then_some(None))
        })?
    }

    /// `parent` with `tokens` and `appearance` over it. With no parent and
    /// no appearance it is `tokens`' own parse, shared.
    pub(crate) fn over(
        parent: Option<Arc<Scoped>>,
        tokens: &ScopeTokens,
        appearance: Option<ThemeAppearance>,
    ) -> Arc<Scoped> {
        let own = tokens.parsed();
        if parent.is_none() && appearance.is_none() {
            return own.clone();
        }
        Self::with_layer(parent, own.layer.clone(), appearance)
    }

    fn with_layer(
        parent: Option<Arc<Scoped>>,
        layer: Arc<Layer>,
        appearance: Option<ThemeAppearance>,
    ) -> Arc<Scoped> {
        let appearance = appearance.or_else(|| parent.as_ref().and_then(|p| p.appearance));
        Arc::new(Scoped {
            layer,
            parent,
            appearance,
        })
    }
}

enum Value {
    Color(AdaptiveColor),
    Number(f32),
}

/// A scope's value: a color, a number or length, or a color per appearance.
fn parse_value(value: &JsonValue) -> Option<Value> {
    match value {
        JsonValue::Number(n) => n.as_f64().map(|n| Value::Number(n as f32)),
        JsonValue::String(s) => parse_color(s)
            .map(|c| Value::Color(c.into()))
            .or_else(|| parse_number(s).map(Value::Number)),
        JsonValue::Object(pair) => {
            let light = parse_color(pair.get("light")?.as_str()?)?;
            let dark = parse_color(pair.get("dark")?.as_str()?)?;
            Some(Value::Color(AdaptiveColor::new(light, dark)))
        }
        _ => None,
    }
}

/// A CSS length or number: `12`, `12px`, `0.75rem` (16 points each),
/// `150ms`.
pub(crate) fn parse_number(s: &str) -> Option<f32> {
    let s = s.trim();
    let (n, scale) = if let Some(n) = s.strip_suffix("rem") {
        (n, 16.0)
    } else if let Some(n) = s.strip_suffix("px") {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix("ms") {
        (n, 1.0)
    } else {
        (s, 1.0)
    };
    n.trim()
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .map(|n| n * scale)
}

/// What a scope provides to what is inside it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScopeContext(pub(crate) Memo<Arc<Scoped>>);

/// The theme scope where it was captured, to provide again under another
/// parent: a toast stack drawn in a dialog's modal reads its `Toaster`'s
/// scope, not the dialog's.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CapturedScope(Option<ScopeContext>);

/// The scope around the current component (none: the app's theme).
pub(crate) fn capture_scope() -> CapturedScope {
    CapturedScope(use_context::<ScopeContext>())
}

impl CapturedScope {
    /// Provides it to what the current component makes, over any scope
    /// around it.
    pub(crate) fn provide(self) {
        let scope = self
            .0
            .unwrap_or_else(|| ScopeContext(computed(|| Arc::new(Scoped::default()))));
        provide_context(scope);
    }
}

/// Provides `scope` (made over the scope around the current component, if
/// any) to what the current component makes, and returns its theme.
fn provide_with(scope: impl Fn(Option<Arc<Scoped>>) -> Arc<Scoped> + 'static) -> Theme {
    let parent_scope = use_context::<ScopeContext>();
    // A parent gone before this scope (its owner disposed first, as a page
    // is taken down) is read as none rather than panicking.
    let merged = computed(move || scope(parent_scope.and_then(|p| p.0.try_get())));
    provide_context(ScopeContext(merged));
    Theme::of_scope(merged)
}

/// Provides, to what the current component makes, the scope around it
/// with `colors` over it (token names and values, read in a binding) and
/// `appearance` forced when it gives one, and returns its theme: a part
/// that draws the library's components in other colors (a selection bar's
/// destructive action, a dark bar).
pub(crate) fn provide_over(
    colors: impl Fn() -> Vec<(&'static str, AdaptiveColor)> + 'static,
    appearance: impl Fn() -> Option<ThemeAppearance> + 'static,
) -> Theme {
    provide_with(move |parent| {
        let mut layer = Layer::default();
        for (name, color) in colors() {
            layer.set_color(name, color);
        }
        Scoped::with_layer(parent, Arc::new(layer), appearance())
    })
}

/// Provides a theme scope to what the current component makes from now
/// on, however deep, without a view: `ThemeScope`'s values and nesting, for
/// a component that wraps the library's components and would otherwise put
/// a `ThemeScope` around each instance. Returns the scope's theme (to paint
/// the component's own root, as `ThemeScope`'s `surface` does).
///
/// `tokens` takes what `ThemeScope`'s `tokens` setter takes: a value, a
/// signal, memo or prop of it, or a closure returning one; a change reaches
/// what read it. A `ScopeTokens` is parsed once and shared by its clones:
/// pass clones of one table kept for every instance (a `static`), not a
/// table made per instance.
///
/// ```ignore
/// static TOOLBAR: LazyLock<ScopeTokens> =
///     LazyLock::new(|| ScopeTokens::new().set("button-radius", "0px"));
///
/// #[component]
/// fn ToolbarButton(props: ToolbarButtonProps, _cx: Scope<NoEvent>) -> impl IntoElement {
///     provide_theme_scope(TOOLBAR.clone());
///     button().variant(ButtonVariant::Ghost).child(props.children)
/// }
/// ```
pub fn provide_theme_scope<M>(tokens: impl IntoProp<ScopeTokens, M>) -> Theme {
    provide_theme_scope_with(tokens, Reactive::Static(None))
}

/// [`provide_theme_scope`] that also forces `appearance` (as `ThemeScope`'s
/// `appearance`: a `ThemeAppearance`, `None` keeping the one around it, or a
/// signal, memo, prop or closure of it).
pub fn provide_theme_scope_with<M, N>(
    tokens: impl IntoProp<ScopeTokens, M>,
    appearance: impl IntoProp<Option<ThemeAppearance>, N>,
) -> Theme {
    let tokens = tokens.into_prop();
    let appearance = appearance.into_prop();
    provide_with(move |parent| Scoped::over(parent, &tokens.get(), appearance.get()))
}

/// The props of [`ThemeScope`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ThemeScopeProps {
    /// Token values for the library's components inside, by name (kebab-case,
    /// as in a theme file): `{ primary: "#2563eb", "button-radius": "0px" }`.
    /// Inner scopes win over outer ones. Tokens derived from the ones set
    /// follow them (`button-default` follows `primary`).
    #[prop(default)]
    pub tokens: Prop<ScopeTokens>,
    /// Draw the library's components inside in this appearance (`"light"`
    /// or `"dark"`); left out, they follow the app's.
    pub appearance: Prop<Option<ThemeAppearance>>,
    /// Paint the scope's `background` behind its content and give its text
    /// the scope's `foreground`: a block that shows another theme as a
    /// surface of its own.
    #[prop(default)]
    pub surface: Prop<bool>,
    /// The content.
    pub children: Prop<Children>,
}

/// Other token values, and optionally a forced light or dark appearance,
/// for the library's components inside it. Scopes nest: an inner one's
/// values win. What the library does not draw (the app's own Tailwind
/// classes, NSH's native controls) keeps the app's theme. The app's `class`
/// and `style` lay it out; it is a plain view ([`provide_theme_scope`]
/// gives the scope without one).
#[component]
pub fn ThemeScope(props: ThemeScopeProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = provide_theme_scope_with(props.tokens, props.appearance);
    view()
        .style_when(props.surface, move |s| {
            s.bg(move || t.color(BACKGROUND))
                .text_color(move || t.color(FOREGROUND))
        })
        .child(props.children)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_one_parse() {
        let table = ScopeTokens::new().set("primary", "#2563eb");
        let copy = table.clone();
        assert!(Arc::ptr_eq(table.parsed(), copy.parsed()));
        // Over no scope and forcing nothing, a scope is the shared parse.
        assert!(Arc::ptr_eq(
            &Scoped::over(None, &copy, None),
            table.parsed()
        ));
        // Over a parent it is a node holding the same values.
        let parent = ScopeTokens::new().set("radius", 0).parsed().clone();
        let child = Scoped::over(Some(parent.clone()), &copy, None);
        assert!(Arc::ptr_eq(&child.layer, &table.parsed().layer));
        assert!(Arc::ptr_eq(child.parent.as_ref().unwrap(), &parent));
        // A changed copy is parsed again, the table kept.
        let changed = copy.set("primary", "#e11d48");
        assert!(!Arc::ptr_eq(changed.parsed(), table.parsed()));
        assert_ne!(
            changed.parsed().color("primary"),
            table.parsed().color("primary")
        );
    }

    #[test]
    fn the_nearest_scope_that_sets_a_name_wins() {
        let outer = ScopeTokens::new()
            .set("primary", "#2563eb")
            .set("button-radius", 4);
        let inner = ScopeTokens::new().set("button-radius", "#e11d48");
        let chain = Scoped::over(
            Some(Scoped::over(None, &outer, Some(ThemeAppearance::Dark))),
            &inner,
            None,
        );
        // Set as a color inside, it is no number there.
        assert_eq!(chain.number("button-radius"), None);
        assert!(chain.color("button-radius").is_some());
        assert!(chain.color("primary").is_some());
        assert_eq!(chain.appearance, Some(ThemeAppearance::Dark));
        assert!(!chain.is_empty());
        assert!(Scoped::over(None, &ScopeTokens::new(), None).is_empty());
    }
}
