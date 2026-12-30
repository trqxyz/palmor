//! What the desktop offers: file dialogs, notifications, the dark theme, one running copy.
//!
//! Linux and the BSDs are asked over D-Bus, Windows and macOS through their own libraries.

#[cfg(not(any(windows, target_os = "macos")))]
mod dbus;
mod dialog;
mod instance;
mod notify;
mod theme;

pub use dialog::FileDialog;
pub(crate) use instance::{Instance, claim};
pub use notify::notify;
pub(crate) use theme::Theme;
