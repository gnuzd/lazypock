Vendored from https://github.com/longbridge/nsh-longbridge @ 9fca104 so the app
builds against the released nsh 0.8.1 instead of NSH's dev line.

Three edits only, each marked with an `nsh 0.8.1` comment in the source:

- src/components/slider.rs: `input_modality()` (0.8.1 has no getter)
- src/components/data_table.rs: same, for the focus-visible class
- src/components/dialog.rs: `Dialog::auto_focus` (dev line only)

Drop this copy when nsh-longbridge releases a version that targets 0.8.x.
