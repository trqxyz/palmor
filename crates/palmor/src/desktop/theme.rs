//! The dark or light theme of the desktop, for `prefers-color-scheme`, and whether a screen
//! reader is running.
//!
//! Wayland itself does not tell them, D-Bus does. On Windows and macOS the window knows both.

use blitz_traits::shell::ColorScheme;
use std::sync::mpsc::Receiver;
#[cfg(not(any(windows, target_os = "macos")))]
use std::time::Duration;

#[cfg(not(any(windows, target_os = "macos")))]
/// Waiting longer for the first answer would be noticed when the app starts
const PATIENCE: Duration = Duration::from_millis(5);

pub(crate) struct Theme(Receiver<ColorScheme>);

impl Theme {
    /// Ask in the background. `changed` hears of every later change, and of an answer that
    /// came too late for [`first`](Self::first). `reader` hears when a screen reader runs.
    pub fn watch(
        changed: impl Fn(ColorScheme) + Send + 'static,
        #[cfg(feature = "accessibility")] reader: impl Fn() + Send + 'static,
    ) -> Self {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        // The first answer waits in the channel. Once `first` is done, the channel is closed.
        let tell = move |scheme| {
            if sender.try_send(scheme).is_err() {
                changed(scheme);
            }
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let thread = std::thread::Builder::new()
                .name("palmor-theme".into())
                .stack_size(128 << 10);
            // Without the portal the theme stays light
            let _ = thread.spawn(move || {
                listen(
                    tell,
                    #[cfg(feature = "accessibility")]
                    reader,
                )
            });
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            drop(tell);
            #[cfg(feature = "accessibility")]
            drop(reader);
        }
        Self(receiver)
    }

    pub fn first(self) -> Option<ColorScheme> {
        #[cfg(any(windows, target_os = "macos"))]
        return self.0.try_recv().ok();
        #[cfg(not(any(windows, target_os = "macos")))]
        self.0.recv_timeout(PATIENCE).ok()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn listen(
    tell: impl Fn(ColorScheme),
    #[cfg(feature = "accessibility")] reader: impl Fn(),
) -> Result<(), String> {
    use super::dbus::{Arg, Connection};

    const SPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";
    let scheme = |value: &Arg| match value.plain() {
        Arg::U32(1) => ColorScheme::Dark,
        _ => ColorScheme::Light,
    };
    let settings = [
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    ];
    let mut bus = Connection::session(Some(Duration::from_secs(30)))?;
    bus.subscribe(
        "type='signal',interface='org.freedesktop.portal.Settings',member='SettingChanged',\
         arg0='org.freedesktop.appearance'",
    )?;
    if let Ok(answer) = bus.call(settings, "Read", &[SPACE.into(), KEY.into()])
        && let Some(value) = answer.first()
    {
        tell(scheme(value));
    }
    #[cfg(feature = "accessibility")]
    {
        bus.subscribe(
            "type='signal',interface='org.freedesktop.DBus.Properties',path='/org/a11y/bus',\
             member='PropertiesChanged',arg0='org.a11y.Status'",
        )?;
        let properties = [
            "org.a11y.Bus",
            "/org/a11y/bus",
            "org.freedesktop.DBus.Properties",
        ];
        let question = ["org.a11y.Status".into(), "IsEnabled".into()];
        if let Ok(answer) = bus.call(properties, "Get", &question)
            && answer.first().map(Arg::plain) == Some(&Arg::Bool(true))
        {
            reader();
        }
    }
    bus.wait_forever()?;
    loop {
        let signal = bus.next_signal()?;
        #[cfg(feature = "accessibility")]
        if signal.member == "PropertiesChanged" {
            let changes = signal.args.get(1);
            if changes.and_then(|c| c.get("IsEnabled")) == Some(&Arg::Bool(true)) {
                reader();
            }
            continue;
        }
        if let [Arg::Str(space), Arg::Str(key), value] = &signal.args[..]
            && space == SPACE
            && key == KEY
        {
            tell(scheme(value));
        }
    }
}
