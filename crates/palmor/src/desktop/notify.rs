/// Show a notification of the desktop. Waits for the desktop's answer, usually a few
/// milliseconds, so prefer a command or [`Cx::spawn`](crate::Cx::spawn).
///
/// `app` is the id of the app: the name and the icon come from its `.desktop` file.
#[cfg(unix)]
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

#[cfg(not(unix))]
pub fn notify(_: &str, _: &str, _: &str) -> Result<(), String> {
    Err("notifications are not supported on this system yet".into())
}
