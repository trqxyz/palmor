//! What the desktop offers: file dialogs, notifications, the dark theme, one running copy.

#[cfg(unix)]
mod dbus;
mod dialog;
mod instance;
mod notify;
mod theme;

pub use dialog::FileDialog;
pub(crate) use instance::{Instance, claim};
pub use notify::notify;
pub(crate) use theme::Theme;
