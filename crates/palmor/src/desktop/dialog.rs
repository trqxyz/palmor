use std::path::PathBuf;

/// The system's dialog for choosing files. It waits for the user, so call it from a command or
/// inside of [`Cx::spawn`](crate::Cx::spawn), not on the window's thread:
///
/// ```no_run
/// # palmor::App::new("a").on("#open", "click", |cx| {
/// cx.spawn(
///     || palmor::FileDialog::new().filter("Pictures", &["png", "jpg"]).open(),
///     |cx, files| {
///         if let Ok(files) = files {
///             cx.query("#name").set_text(format!("{files:?}"));
///         }
///     },
/// );
/// # });
/// ```
#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    title: String,
    name: Option<String>,
    folder: Option<PathBuf>,
    filters: Vec<(String, Vec<String>)>,
    multiple: bool,
    directory: bool,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn title(mut self, title: &str) -> Self {
        self.title = title.into();
        self
    }
    /// The suggested name of a new file
    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.into());
        self
    }
    /// The folder to start in
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }
    /// Offer only files with these extensions. Several filters become a choice.
    pub fn filter(mut self, name: &str, extensions: &[impl AsRef<str>]) -> Self {
        let extensions = extensions.iter().map(|e| e.as_ref().into()).collect();
        self.filters.push((name.into(), extensions));
        self
    }
    /// The `accept` attribute of a file input, like `.csv, image/*`
    pub(crate) fn accept(self, accept: &str) -> Self {
        let mut extensions = Vec::new();
        for part in accept.split(',').map(|p| p.trim().to_ascii_lowercase()) {
            let known: &[&str] = match part.as_str() {
                "" => continue,
                "image/*" => &[
                    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif", "ico",
                ],
                "audio/*" => &["mp3", "ogg", "opus", "flac", "wav", "m4a", "aac"],
                "video/*" => &["mp4", "webm", "mkv", "mov", "avi", "ogv"],
                "image/jpeg" => &["jpg", "jpeg"],
                "image/svg+xml" => &["svg"],
                "text/plain" => &["txt"],
                "text/html" => &["html", "htm"],
                "text/markdown" => &["md"],
                "text/javascript" => &["js", "mjs"],
                "audio/mpeg" => &["mp3"],
                extension if extension.starts_with('.') => &[&extension[1..]],
                // For most types the name is the extension: `image/png`, `application/pdf`
                kind => match kind.split_once('/') {
                    Some((_, name)) if name.chars().all(|c| c.is_ascii_alphanumeric()) => &[name],
                    // Rather show all files than hide the right ones
                    _ => return self,
                },
            };
            extensions.extend(known.iter().map(|e| e.to_string()));
        }
        match extensions.is_empty() {
            true => self,
            false => self.filter(accept, &extensions),
        }
    }
    /// Allow choosing more than one
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }
    /// Choose folders instead of files
    pub fn directory(mut self) -> Self {
        self.directory = true;
        self
    }

    /// Ask for existing files. Empty when the user cancels.
    pub fn open(&self) -> Result<Vec<PathBuf>, String> {
        self.show("OpenFile")
    }

    /// Ask where to save a file. `None` when the user cancels.
    pub fn save(&self) -> Result<Option<PathBuf>, String> {
        Ok(self.show("SaveFile")?.into_iter().next())
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn show(&self, member: &str) -> Result<Vec<PathBuf>, String> {
        let mut dialog = rfd::AsyncFileDialog::new();
        if !self.title.is_empty() {
            dialog = dialog.set_title(&self.title);
        }
        if let Some(name) = &self.name {
            dialog = dialog.set_file_name(name);
        }
        if let Some(folder) = &self.folder {
            dialog = dialog.set_directory(folder);
        }
        for (name, extensions) in &self.filters {
            let extensions: Vec<_> = extensions
                .iter()
                .map(|e| e.trim_start_matches("*.").trim_start_matches('.'))
                .collect();
            dialog = dialog.add_filter(name, &extensions);
        }
        let one = |file: Option<rfd::FileHandle>| file.into_iter().collect();
        let files: Vec<rfd::FileHandle> = pollster::block_on(async {
            match (member, self.directory, self.multiple) {
                ("SaveFile", ..) => one(dialog.save_file().await),
                (_, true, true) => dialog.pick_folders().await.unwrap_or_default(),
                (_, true, false) => one(dialog.pick_folder().await),
                (_, false, true) => dialog.pick_files().await.unwrap_or_default(),
                (_, false, false) => one(dialog.pick_file().await),
            }
        });
        Ok(files.iter().map(|file| file.path().to_owned()).collect())
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn show(&self, member: &str) -> Result<Vec<PathBuf>, String> {
        use super::dbus::{Arg, Connection};
        use std::os::unix::ffi::OsStrExt as _;

        let mut options = vec![("handle_token", "palmor".into())];
        if member == "OpenFile" {
            options.push(("multiple", Arg::Bool(self.multiple)));
            options.push(("directory", Arg::Bool(self.directory)));
        }
        if let Some(name) = &self.name {
            options.push(("current_name", name.as_str().into()));
        }
        if let Some(folder) = &self.folder {
            let bytes = folder.as_os_str().as_bytes().iter().chain(&[0]);
            let bytes = bytes.map(|&b| Arg::Byte(b)).collect();
            options.push(("current_folder", Arg::Array("y".into(), bytes)));
        }
        if !self.filters.is_empty() {
            let filters = self.filters.iter().map(|(name, extensions)| {
                let globs = extensions.iter().map(|extension| {
                    let glob = any_case(extension.trim_start_matches("*.").trim_start_matches('.'));
                    Arg::Struct(vec![Arg::U32(0), glob.as_str().into()])
                });
                let globs = Arg::Array("(us)".into(), globs.collect());
                Arg::Struct(vec![name.as_str().into(), globs])
            });
            options.push(("filters", Arg::Array("(sa(us))".into(), filters.collect())));
        }

        let mut bus = Connection::session(Some(std::time::Duration::from_secs(30)))?;
        // Listen before asking, the answer may come at once
        bus.subscribe(
            "type='signal',interface='org.freedesktop.portal.Request',member='Response'",
        )?;
        let portal = [
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.FileChooser",
        ];
        let title = match (self.title.as_str(), member) {
            ("", "SaveFile") => "Save",
            ("", _) => "Open",
            (title, _) => title,
        };
        let request = bus.call(
            portal,
            member,
            &["".into(), title.into(), Arg::options(options)],
        )?;
        let request = request.first().and_then(Arg::as_str).unwrap_or_default();
        bus.wait_forever()?;
        loop {
            let signal = bus.next_signal()?;
            if signal.path != request || signal.member != "Response" {
                continue;
            }
            let [Arg::U32(code), results] = &signal.args[..] else {
                return Err("the file dialog gave no answer".into());
            };
            let uris = match (code, results.get("uris")) {
                (0, Some(Arg::Array(_, uris))) => uris.as_slice(),
                // 1: cancelled by the user
                (1, _) => &[],
                _ => return Err("the file dialog was closed by the system".into()),
            };
            return Ok(uris
                .iter()
                .filter_map(|uri| url::Url::parse(uri.as_str()?).ok()?.to_file_path().ok())
                .collect());
        }
    }
}

/// The dialogs compare names exactly, but `PHOTO.PNG` is a `png` too
#[cfg(not(any(windows, target_os = "macos")))]
fn any_case(extension: &str) -> String {
    let letters = extension.chars().map(|c| {
        if c.is_ascii_alphabetic() {
            format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase())
        } else {
            c.to_string()
        }
    });
    format!("*.{}", letters.collect::<String>())
}
