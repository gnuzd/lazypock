//! Warnings in debug builds about how a component is used: a prop the
//! component reads once, when it is made, changed later.

use nsh_core::prelude::*;

/// In debug builds, warns once with `message` when `changed` first holds:
/// a choice read when the component was made (controlled or not, which
/// root it has) that the app has since changed, which the component does
/// not follow. Release builds do nothing.
pub(crate) fn warn_once_when(changed: impl Fn() -> bool + 'static, message: &'static str) {
    #[cfg(debug_assertions)]
    {
        let warned = std::cell::Cell::new(false);
        effect(move || {
            if changed() && !warned.replace(true) {
                log::warn!("{message}");
            }
        });
    }
    #[cfg(not(debug_assertions))]
    let _ = (changed, message);
}
