//! `Empty` and its parts: an empty state (an empty list, a search with no
//! results, a first-run page, a missing permission), laid out as a media,
//! a title, a description and actions, centered in the room it fills. No
//! behavior. API: `docs/components/empty.md`.

use nsh_core::prelude::*;

use crate::{
    foundation::{
        class::Classes,
        icon::{
            icon_size_here, icon_size_token, provide_icon_side, provide_text_color, text_color_here,
        },
        typography::{line_height, medium},
    },
    theme::{
        seeds::SPACING,
        semantic::{BORDER, FOREGROUND, MUTED, MUTED_FOREGROUND, RADIUS_LG, TEXT_LG, TEXT_SM},
        theme,
    },
    tokens,
};

tokens! {
    /// The edge the app's `border` class draws (dashed).
    EMPTY_BORDER: Color = "empty-border" => |t| t.color(BORDER),
    /// The description's text.
    EMPTY_DESCRIPTION_FOREGROUND: Color = "empty-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The fill of the media's square (`variant="icon"`).
    EMPTY_MEDIA: Color = "empty-media" => |t| t.color(MUTED),
    /// The icon in the media's square (`variant="icon"`).
    EMPTY_MEDIA_FOREGROUND: Color = "empty-media-foreground" => |t| t.color(FOREGROUND),
    /// The empty state's corner radius (seen with a `border` or a fill).
    EMPTY_RADIUS: Length = "empty-radius" => |t| t.length(RADIUS_LG),
    /// The empty state's padding; twice this in a window at least 768
    /// wide (`p-6 md:p-12`).
    EMPTY_PADDING: Length = "empty-padding" => |t| t.length(SPACING) * 6.0,
    /// The gap between the header and the content.
    EMPTY_GAP: Length = "empty-gap" => |t| t.length(SPACING) * 6.0,
    /// The gap between the media, the title and the description.
    EMPTY_HEADER_GAP: Length = "empty-header-gap" => |t| t.length(SPACING) * 2.0,
    /// The gap between the content's children.
    EMPTY_CONTENT_GAP: Length = "empty-content-gap" => |t| t.length(SPACING) * 4.0,
    /// The widest the header and the content get: Tailwind's `max-w-sm`.
    EMPTY_MAX_WIDTH: Length = "empty-max-width" => |t| t.px(384.0),
    /// The side of the media's square (`variant="icon"`).
    EMPTY_MEDIA_SIZE: Length = "empty-media-size" => |t| t.length(SPACING) * 10.0,
    /// The side of icons in the media's square (`variant="icon"`).
    EMPTY_MEDIA_ICON_SIZE: Length = "empty-media-icon-size" => |t| t.length(SPACING) * 6.0,
    /// The title's text size: Tailwind's `text-lg`.
    EMPTY_TITLE_FONT_SIZE: Length = "empty-title-font-size" => |t| t.length(TEXT_LG),
    /// The description's text size: Tailwind's `text-sm`.
    EMPTY_DESCRIPTION_FONT_SIZE: Length = "empty-description-font-size" => |t| t.length(TEXT_SM),
}

/// The window width from which the padding doubles: Tailwind's `md`.
const WIDE: f32 = 768.0;

/// How an `EmptyMedia` draws its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum EmptyMediaVariant {
    /// Its content as it is (an image, avatars, an icon at its own size).
    #[default]
    Default,
    /// An icon in a tinted square.
    Icon,
}

nsh_core::static_reactive!(EmptyMediaVariant: EmptyMediaVariant);

/// The props of [`Empty`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyProps {
    /// Its parts: `EmptyHeader`, `EmptyContent`, in order.
    pub children: Prop<Children>,
}

/// An empty state: what is missing and what to do about it, as an
/// `EmptyHeader` (`EmptyMedia`, `EmptyTitle`, `EmptyDescription`) and an
/// `EmptyContent`, centered in the room it fills in its parent. For a
/// dashed box around it, give it `class="border"`. Not interactive: the
/// controls inside work as usual.
#[component]
pub fn Empty(props: EmptyProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    // Inside a part that colors its text (a card, a dialog), keep its
    // color; elsewhere NSH's own text color is black in both appearances.
    let colored = text_color_here();
    provide_text_color();
    let root = view()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(move || t.length(EMPTY_GAP))
        .text_center()
        // Classes, so the app's class goes over them: `flex-none`, `p-4`,
        // `border-solid`, another edge color. `flex-auto`, not `flex-1`:
        // grown from its content's size, it keeps at least its content
        // (NSH has no automatic minimum size; spec, Decisions 6).
        .app_class(move || {
            let wide = window().width >= px(WIDE);
            let padding = t.length(EMPTY_PADDING) * if wide { 2.0 } else { 1.0 };
            Some(
                Classes::new()
                    .push("flex-auto min-w-0 border-dashed")
                    .length("", "p", padding)
                    .length("", "rounded", t.length(EMPTY_RADIUS))
                    .color("", "border", t.color(EMPTY_BORDER))
                    .build(),
            )
        });
    let root = if colored {
        root
    } else {
        root.text_color(move || t.color(FOREGROUND))
    };
    root.child(props.children)
}

/// The props of [`EmptyHeader`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyHeaderProps {
    /// Its parts: `EmptyMedia`, `EmptyTitle`, `EmptyDescription`.
    pub children: Prop<Children>,
}

/// An empty state's media, title and description: a centered column, at
/// most `empty-max-width` wide.
#[component]
pub fn EmptyHeader(props: EmptyHeaderProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    view()
        .flex_col()
        .items_center()
        .gap(move || t.length(EMPTY_HEADER_GAP))
        .text_center()
        .app_class(move || {
            Some(
                Classes::new()
                    .length("", "max-w", t.length(EMPTY_MAX_WIDTH))
                    .build(),
            )
        })
        .child(props.children)
}

/// The props of [`EmptyMedia`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyMediaProps {
    /// How it is drawn: `default` its content as it is; `icon` an icon in
    /// a tinted square.
    #[prop(default)]
    pub variant: Prop<EmptyMediaVariant>,
    /// Its content: an `Icon`, an `Image`, an `AvatarGroup`.
    pub children: Prop<Children>,
}

/// An empty state's picture, above its title: an icon in a tinted square
/// (`variant="icon"`), or its content as it is. Decorative: hidden from
/// screen readers.
#[component]
pub fn EmptyMedia(props: EmptyMediaProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let variant = props.variant;
    let icon = move || variant.get() == EmptyMediaVariant::Icon;
    // The square's icons take its icon size; as it is, an icon takes the
    // size it would take here without the media.
    let here = icon_size_here();
    provide_icon_side(move || {
        if icon() {
            t.length(EMPTY_MEDIA_ICON_SIZE)
        } else {
            t.length(icon_size_token(here.get()))
        }
    });
    view()
        .accessible(false)
        .accessibility_elements_hidden(true)
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        // Classes, so the app's class goes over them (`size-12
        // rounded-full bg-primary/10`, `mb-0`).
        .app_class(move || {
            let classes = Classes::new().length("", "mb", t.length(SPACING) * 2.0);
            let classes = if icon() {
                classes
                    .length("", "size", t.length(EMPTY_MEDIA_SIZE))
                    .length("", "rounded", t.length(RADIUS_LG))
                    .color("", "bg", t.color(EMPTY_MEDIA))
                    .color("", "text", t.color(EMPTY_MEDIA_FOREGROUND))
            } else {
                classes
            };
            Some(classes.build())
        })
        .child(props.children)
}

/// The props of [`EmptyTitle`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyTitleProps {
    /// The title: text.
    pub children: Prop<Children>,
}

/// An empty state's title: what is missing. A heading for screen readers.
#[component]
pub fn EmptyTitle(props: EmptyTitleProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let font_size = move || t.length(EMPTY_TITLE_FONT_SIZE);
    text("")
        .role(AccessibilityRole::Header)
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .font_weight(medium(t))
        .child(props.children)
}

/// The props of [`EmptyDescription`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyDescriptionProps {
    /// The description: text.
    pub children: Prop<Children>,
}

/// An empty state's description, under its title: smaller, muted text.
#[component]
pub fn EmptyDescription(props: EmptyDescriptionProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let font_size = move || t.length(EMPTY_DESCRIPTION_FONT_SIZE);
    text("")
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .text_color(move || t.color(EMPTY_DESCRIPTION_FOREGROUND))
        .child(props.children)
}

/// The props of [`EmptyContent`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct EmptyContentProps {
    /// What to do: buttons, a search field, a link.
    pub children: Prop<Children>,
}

/// An empty state's actions, under its header: a centered column, as wide
/// as its parent up to `empty-max-width`. Buttons side by side are a row
/// inside it.
#[component]
pub fn EmptyContent(props: EmptyContentProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let font_size = move || t.length(TEXT_SM);
    view()
        .flex_col()
        .items_center()
        .gap(move || t.length(EMPTY_CONTENT_GAP))
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .app_class(move || {
            Some(
                Classes::new()
                    .push("w-full min-w-0")
                    .length("", "max-w", t.length(EMPTY_MAX_WIDTH))
                    .build(),
            )
        })
        .child(props.children)
}
