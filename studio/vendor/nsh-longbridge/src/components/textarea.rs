//! `Textarea`: a text area on NSH's host text field with several
//! lines. Foundation's field look with Input's tokens; it grows with its
//! text from `textarea-min-height`. API: `docs/components/textarea.md`.

use nsh_core::{Size as Extent, element::input as host_input, prelude::*};

use super::{
    input::{
        HostEvent, InputCaretEvent, InputPasteEvent, InputVariant, font_size_token, padding_token,
        pass_host_events,
    },
    input_group,
};
use crate::{
    foundation::{
        debug,
        field::{
            self, INPUT_BORDER_WIDTH, INPUT_FOREGROUND, INPUT_PLACEHOLDER_FOREGROUND, Joined, Kind,
            field_look,
        },
        field_ref::FieldRef,
        size::Size,
        typography::line_height,
    },
    theme::{seeds::SPACING, theme},
    tokens,
};

tokens! {
    /// The textarea's least height; it grows with its text from there.
    TEXTAREA_MIN_HEIGHT: Length = "textarea-min-height" => |t| t.length(SPACING) * 16.0,
    /// The space above and below the text.
    TEXTAREA_PADDING_Y: Length = "textarea-padding-y" => |t| t.length(SPACING) * 2.0,
}

/// The props of [`Textarea`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TextareaProps {
    /// The value (controlled): the app owns it, `onChange` reports each
    /// edit and the app sets it back. Unset when the textarea is made, it
    /// keeps its own text, from `defaultValue`.
    pub value: Prop<Option<SharedString>>,
    /// The first text of a textarea that keeps its own (no `value`).
    #[prop(default)]
    pub default_value: Prop<SharedString>,
    /// Shown while it is empty (the app's words).
    pub placeholder: Prop<Option<SharedString>>,
    /// Its size (`xs`, `sm`, `md`, `lg`): the text and the horizontal
    /// padding, so its text lines up with an Input's of the same size. Its
    /// height follows its text. Inside an `InputGroup`, the group's size is
    /// taken instead.
    #[prop(default)]
    pub size: Prop<Size>,
    /// `unstyled` leaves the frame to what is around the textarea (a
    /// message box with its buttons), which then shows the focus too: no
    /// edge, fill, padding or ring, a least height of one line. Read when
    /// the textarea is made; nothing inside an `InputGroup`.
    #[prop(default)]
    pub variant: Prop<InputVariant>,
    /// No editing and no focus, out of the Tab order, at half opacity. Or'ed
    /// with an enclosing `Field`'s or `FieldSet`'s.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Its text can be focused, selected and copied, not changed; it looks
    /// as at rest.
    #[prop(default)]
    pub readonly: Prop<bool>,
    /// The app's checks reject the value: a destructive edge (and ring
    /// while focused); screen readers say it is invalid. Or'ed with an
    /// enclosing `Field`'s.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// What Return does: a line break (the default), or submit
    /// (Shift / Option / Alt + Return still break the line).
    #[prop(default = SubmitBehavior::Newline)]
    pub submit_behavior: Prop<SubmitBehavior>,
    /// Automatic capitals (the platform's by default).
    pub auto_capitalize: Prop<Option<AutoCapitalize>>,
    /// The system's corrections (the platform's by default).
    pub auto_correct: Prop<Option<bool>>,
    /// At most this many characters.
    pub max_length: Prop<Option<u32>>,
    /// Focused when it appears (not while `disabled`).
    #[prop(default)]
    pub auto_focus: Prop<bool>,
    /// Whether a paste inserts its text (`insert`, the default) or only
    /// reports it to `onPaste` (`report`).
    #[prop(default)]
    pub paste_behavior: Prop<PasteBehavior>,
    /// Pasted files larger than this many bytes are not read: `onPaste`
    /// lists them in `tooLarge`. Every file is read by default.
    pub paste_max_size: Prop<Option<u64>>,
    /// What screen readers call it. Set it even beside a visible `Label`:
    /// a label does not name its field for screen readers.
    pub accessibility_label: Prop<Option<SharedString>>,
}

/// The events of a [`Textarea`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum TextareaEvent {
    /// The text changed (each edit): the new text.
    #[args(value)]
    Change(String),
    /// Return was pressed with `submitBehavior` `submit` or
    /// `blurAndSubmit`: the text.
    #[args(value)]
    Submit(String),
    /// It took the keyboard focus.
    Focus,
    /// It lost the keyboard focus.
    Blur,
    /// A key was pressed, before the text changes: the typed text,
    /// `Backspace`, `Enter` (and `Escape`, `ArrowUp`, `ArrowDown` where
    /// the platform's field reports them). It prevents nothing: a key the
    /// app takes over is bound with `nsh/keymap`.
    #[args(key)]
    KeyPress(String),
    /// The user pasted, before the `onChange` of the text it inserts: the
    /// text, files with their bytes, local files' URLs.
    #[args(event)]
    Paste(InputPasteEvent),
    /// The selection or the caret moved (UTF-16 units; a caret when
    /// equal).
    SelectionChange {
        /// Where it starts.
        start: u32,
        /// Where it ends.
        end: u32,
    },
    /// An input method's composition started, changed or ended. The
    /// committed text reaches `onChange` first.
    CompositionChange {
        /// A composition is going on.
        composing: bool,
        /// The text being composed, empty once it ends.
        text: String,
    },
    /// The size of the text changed.
    #[args(size)]
    ContentSizeChange(Extent<Points>),
    /// The caret moved: with the selection, or as the text scrolled or
    /// wrapped again. Where it is, to place what opens at it (an `@`
    /// mention's suggestions).
    #[args(event)]
    CaretMove(InputCaretEvent),
}

impl From<HostEvent> for TextareaEvent {
    fn from(event: HostEvent) -> Self {
        match event {
            HostEvent::KeyPress(key) => Self::KeyPress(key),
            HostEvent::Paste(paste) => Self::Paste(paste),
            HostEvent::SelectionChange(start, end) => Self::SelectionChange { start, end },
            HostEvent::CompositionChange(composing, text) => {
                Self::CompositionChange { composing, text }
            }
            HostEvent::ContentSizeChange(size) => Self::ContentSizeChange(size),
            HostEvent::CaretMove(caret) => Self::CaretMove(caret),
        }
    }
}

/// The methods of a [`Textarea`]'s ref.
pub struct TextareaApi {
    field: ElementRef,
    disabled: Prop<bool>,
    joined: Joined,
}

#[methods]
impl TextareaApi {
    /// Takes the keyboard focus (showing the software keyboard); nothing
    /// while disabled.
    pub fn focus(&self) {
        if !self.disabled.get_untracked() && !untracked(|| self.joined.disabled()) {
            self.field.focus();
        }
    }

    /// Gives up the keyboard focus.
    pub fn blur(&self) {
        self.field.blur();
    }

    /// Selects from `start` to `end` (UTF-16 units; a caret when equal).
    pub fn set_selection(&self, start: u32, end: u32) {
        self.field.set_selection(start, end);
    }

    /// Inserts `text` at the caret, over the selection.
    pub fn insert_text(&self, text: String) {
        self.field.insert_text(text);
    }
}

/// A text field of several lines: Input's look, growing with
/// its text from 64 points (an app's `max-h-*` caps it, past which it
/// scrolls inside; an `h-*` fixes it).
#[component(methods = TextareaApi)]
pub fn Textarea(props: TextareaProps, cx: Scope<TextareaEvent>) -> impl IntoElement {
    let t = theme();
    // Inside an `InputGroup`: the group draws the frame and sets the size.
    let group = input_group::current();
    let size = move || group.map_or_else(|| props.size.get(), |g| g.size());
    let font_size = move || t.length(font_size_token(size()));
    let field = element_ref();
    let joined = field::join(cx.__host(), Kind::Focus(field), move || {
        props.disabled.get()
    });
    let disabled = move || props.disabled.get() || joined.disabled();
    // Its first line under its edge and its padding.
    // Its frame is drawn around it (not in a group, which draws one).
    let bare = group.is_none() && props.variant.get_untracked() == InputVariant::Unstyled;
    joined.report_first_line(move || {
        if bare {
            return line_height(font_size()) / 2.0;
        }
        t.length(INPUT_BORDER_WIDTH) + t.length(TEXTAREA_PADDING_Y) + line_height(font_size()) / 2.0
    });
    let invalid = move || props.invalid.get() || joined.invalid();
    let main = group.is_some_and(|g| g.join(field, invalid, disabled));
    let focused = signal(false);
    let report_focus = move |on: bool| {
        focused.set(on);
        if main && let Some(g) = group {
            g.set_focused(on);
        }
    };
    cx.methods(TextareaApi {
        field,
        disabled: props.disabled,
        joined,
    });

    let controlled = props.value.get_untracked().is_some();
    debug::warn_once_when(
        move || props.value.with(Option::is_some) != controlled,
        "a `Textarea`'s `value` went from unset to set, or back: whether a field is controlled is read when it \
         is made, so one made without `value` ignores it and one made with it shows nothing without it. Give \
         `value` from the start (\"\" until the data comes)",
    );
    let el = host_input()
        .multiline(true)
        .element_ref(&field)
        .when(controlled, |el| {
            el.value(move || props.value.get().map(|s| s.to_string()).unwrap_or_default())
        })
        .when(!controlled, |el| {
            el.default_value(move || props.default_value.get().to_string())
        })
        .placeholder(move || {
            props
                .placeholder
                .get()
                .map(|s| s.to_string())
                .unwrap_or_default()
        })
        .submit_behavior(props.submit_behavior)
        .when(props.auto_capitalize.get_untracked().is_some(), |el| {
            el.auto_capitalize(move || props.auto_capitalize.get().unwrap_or_default())
        })
        .when(props.auto_correct.get_untracked().is_some(), |el| {
            el.auto_correct(move || props.auto_correct.get().unwrap_or(true))
        })
        .when(props.max_length.get_untracked().is_some(), |el| {
            el.max_length(move || props.max_length.get().unwrap_or(u32::MAX))
        })
        .auto_focus(move || props.auto_focus.get() && !disabled())
        .readonly(move || props.readonly.get() || disabled())
        .disabled(disabled)
        .optional_label(props.accessibility_label)
        .accessibility_state(move || AccessibilityState {
            invalid: invalid(),
            ..AccessibilityState::default()
        })
        .accessibility_described_by_target(move || joined.described_by())
        .on_change(move |text: &str| cx.emit(TextareaEvent::Change(text.to_owned())))
        .on_submit(move |text: &str| cx.emit(TextareaEvent::Submit(text.to_owned())))
        .on_focus(move || {
            report_focus(true);
            cx.emit(TextareaEvent::Focus)
        })
        .on_blur(move || {
            report_focus(false);
            cx.emit(TextareaEvent::Blur)
        })
        // No height: the host measures its text as it lays out, so the
        // field grows in the same layout as the edit (no frame late).
        .min_h(move || {
            if bare {
                return line_height(font_size());
            }
            t.length(TEXTAREA_MIN_HEIGHT)
                .max(line_height(font_size()) + t.length(INPUT_BORDER_WIDTH) * 2.0)
        })
        .py(move || {
            if bare {
                px(0.0)
            } else {
                t.length(TEXTAREA_PADDING_Y)
            }
        })
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .style_when(true, move |s| {
            s.placeholder_color(move || t.color(INPUT_PLACEHOLDER_FOREGROUND))
        })
        .disabled_style(|s| s.cursor(Cursor::Default));
    let el = pass_host_events(
        el,
        props.paste_behavior,
        props.paste_max_size,
        focused,
        move |event| cx.emit(event.into()),
    );
    match group {
        // The group draws the frame: a transparent area, the whole width of
        // a column (header, area, footer), or the room inline addons leave.
        Some(g) => el
            .w_full()
            .min_w(px(0.0))
            .style_when(move || !g.column(), |s| s.flex_1().self_stretch())
            .app_class(move || Some(input_group::field_class(t, g)))
            .bg(AdaptiveColor::TRANSPARENT)
            .text_color(move || t.color(INPUT_FOREGROUND)),
        None => {
            let el = el
                .w_full()
                // Beside a label in a horizontal field: an equal share of
                // the row.
                .style_when(move || joined.in_row(), |s| s.flex_1().min_w(px(0.0)));
            if bare {
                return el
                    .bg(AdaptiveColor::TRANSPARENT)
                    .text_color(move || t.color(INPUT_FOREGROUND));
            }
            let el = el.px(move || t.length(padding_token(size())));
            field_look(el, t, invalid)
        }
    }
}

/// Rust: `label().html_for(notes)` with `notes` this textarea's ref.
impl From<ComponentRef<Textarea>> for FieldRef {
    fn from(r: ComponentRef<Textarea>) -> Self {
        FieldRef::lazy(move || r.node())
    }
}

nsh_core::static_reactive!(FieldRef: ComponentRef<Textarea>);
