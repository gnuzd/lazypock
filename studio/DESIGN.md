# studio design

The superuser console for lazypock servers. It is an app owned by one person,
used occasionally, on their own machine — so it favours density and directness
over hand-holding.

## System

- **Colour, radius and type come from `src/theme.rs` only.** Three themes
  (graphite, forest, ocean), each loaded in light and dark. Feature code reads
  tokens; it never writes a colour, radius or font size. A missing role gets
  added to the theme, not used inline.
- **`src/components/` is the app's own layer.** `ButtonExt` and `InputExt` give
  one size per control (height, padding, text, radius together);
  `layout::{card, labeled, page_header, centered, muted}` give the shared
  geometry. Pages compose these and the `nsh/base` components they need
  (buttons, inputs, menus, the alert dialog); they never hand-build a
  pressable `view`.
- **Controls are desktop-sized**: 32pt buttons and inputs, 28–36pt rows, hover
  everywhere pressable, pointer and keyboard first. There is no mobile layout.
- **Navigation is a rail and a submenu.** The icon-only rail
  (`components/nav.rs`) picks a section; Collections and Settings open a
  submenu panel beside it, and the page fills the rest. Icons come from
  `nsh-icon-lucide` only, and an icon-only control always carries an
  `accessibility_label`.
- **Focus.** Every action is a `Button`, so it is focusable and Enter/Space
  activate it; `Enter` in a field submits the form it belongs to. The focus ring
  comes from `nsh/base`. Our own `view()`s are never pressable.
- **Silence about secrets.** `DeviceKey` has a hand-written `Debug` that redacts
  the private key, and the key never reaches the screen or a log.

## Motion inventory

One line per state change. Tokens: `instant` 120ms, `fast` 180ms, `base` 240ms,
`slow` 360ms; press uses the soft settle `cubic-bezier(0.22, 1, 0.36, 1)`.

| Screen | State change | Tool | Reduced motion |
|---|---|---|---|
| Welcome | Row hover | transition, `instant` ease-out (translucent wash, no size change) | lands instantly |
| Welcome | Row press (open) | press, `fast` soft settle, scale 0.97 + deepened wash | lands instantly |
| Welcome | Row menu (⋯) opens | `nsh/base` menu: grows out of the trigger, `slow` in / `base` out | honours `reduce_motion` |
| Welcome | Project removed | none — the native alert dialog is still over the list and the rows reflow under it | no motion |
| Welcome | Project added | the new row appears with the list; no motion — a wave on every edit would delay the list the user is reading | no motion |
| Connect | Step becomes Checking / Signing / Enroll | `motion().entering(MotionPreset::FadeInUp)` on the status area, replayed with `play(..)` on each step (450ms, ease-out) | `play` honours `reduce_motion`, so it lands instantly |
| Connect | Button hover / press / disabled | component layer: `instant` wash, `fast` soft settle, opacity for disabled | lands instantly |
| Main | Rail and submenu item hover / press | component layer, as above | lands instantly |
| Main | Section or submenu switch (Collections, Logs, Settings panes) | no motion — the destination is already in hand, so switching is immediate | no motion |
| Collections, Logs | Rows arriving from a fetch | no motion — the list is the point of the screen, and a wave on every refresh would slow a routine glance | no motion |
| Logs | Level chip selection | transition, `instant` (background and border only) | lands instantly |
| Settings | Pane, card, labeled field, button | component layer, as above | lands instantly |
| Any | Toast (saved, exported, refused) | `nsh/base` toaster: slides in from its edge, `MOTION_MS` 200 | honours `reduce_motion` |

A `FadeInUp` is enough for the Connect step because the step *is* the change of
state on that screen: something left and something else arrived. Nothing
animates on load; nothing carries a delay the user has to wait out.

## Not yet verified

The finishing checklist (radius, typography, spacing, alignment, colour,
hover, pressed, other states, motion, accessibility) and the design review are
run on the running app in light and dark. They have **not** been run: this port
was verified with `cargo test` (20 tests, including the demo server's routes and
the envelope handling) and `cargo check --all-targets` only. Run them before
this is called done.
