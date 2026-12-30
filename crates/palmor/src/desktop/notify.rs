/// Show a notification of the desktop. Waits for the desktop's answer, usually a few
/// milliseconds, so prefer a command or [`Cx::spawn`](crate::Cx::spawn).
///
/// `app` is the id of the app: the name and the icon come from its `.desktop` file.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn notify(app: &str, title: &str, body: &str) -> Result<(), String> {
    use super::dbus::{Arg, Connection};

    let mut bus = Connection::session(Some(std::time::Duration::from_secs(5)))?;
    // The body may contain markup, so plain text has to be escaped
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let args = [
        app.into(),
        Arg::U32(0),
        app.into(),
        title.into(),
        body.as_str().into(),
        Arg::strings(&[]),
        Arg::options(vec![("desktop-entry", app.into())]),
        Arg::I32(-1),
    ];
    let to = [
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    ];
    bus.call(to, "Notify", &args).map(|_| ())
}

#[cfg(target_os = "macos")]
pub fn notify(_: &str, title: &str, body: &str) -> Result<(), String> {
    // The text goes in as arguments, so it cannot become a part of the script
    let output = std::process::Command::new("osascript")
        .args(["-e", "on run argv"])
        .args([
            "-e",
            "display notification (item 2 of argv) with title (item 1 of argv)",
        ])
        .args(["-e", "end run", "--", title, body])
        .output()
        .map_err(|e| format!("osascript: {e}"))?;
    match output.status.success() {
        true => Ok(()),
        false => Err(String::from_utf8_lossy(&output.stderr).trim().into()),
    }
}

#[cfg(windows)]
pub fn notify(_: &str, title: &str, body: &str) -> Result<(), String> {
    use tauri_winrt_notification::Toast;

    // Windows only shows notifications of apps that an installer has registered
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .show()
        .map_err(|e| e.to_string())
}
