use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use url::Url;

/// What the UI may reach outside of the app. Everything is denied by default.
///
/// This limits JavaScript and page resources. Rust code is not limited.
#[derive(Clone, Debug, Default)]
pub struct Permissions {
    origins: Vec<String>,
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    programs: Vec<String>,
    links: bool,
    notifications: bool,
    /// Files that the user has chosen in a dialog. Shared by all clones.
    chosen: Arc<Mutex<Vec<PathBuf>>>,
}

impl Permissions {
    pub fn none() -> Self {
        Self::default()
    }
    /// Allow requests to one origin, like `https://api.example.com` (needs the `http` feature).
    /// WebSockets to the same host are allowed too.
    pub fn network(mut self, origin: &str) -> Self {
        let origin =
            Url::parse(origin).unwrap_or_else(|e| panic!("{origin:?} is not an origin: {e}"));
        let origin = match origin.as_str().strip_prefix("ws") {
            Some(rest) => Url::parse(&format!("http{rest}")).expect("the scheme was replaced"),
            None => origin,
        };
        self.origins.push(origin.origin().ascii_serialization());
        self
    }
    /// Allow reading files in a folder (or one file)
    pub fn read(mut self, path: impl Into<PathBuf>) -> Self {
        self.read.push(path.into());
        self
    }
    /// Allow writing files in a folder (or one file)
    pub fn write(mut self, path: impl Into<PathBuf>) -> Self {
        self.write.push(path.into());
        self
    }
    /// Allow running one program
    pub fn run(mut self, program: impl Into<String>) -> Self {
        self.programs.push(program.into());
        self
    }
    /// Allow opening `http(s)` and `mailto` links in the default browser
    pub fn open_links(mut self) -> Self {
        self.links = true;
        self
    }

    /// Allow showing notifications of the desktop
    pub fn notifications(mut self) -> Self {
        self.notifications = true;
        self
    }

    /// Choosing a file in the system's dialog allows reading and writing it
    pub(crate) fn choose(&self, path: &Path) {
        // A new file does not exist yet, its folder does
        let real = path.canonicalize().or_else(|_| {
            let parent = path.parent().unwrap_or(Path::new("/")).canonicalize()?;
            Ok::<_, std::io::Error>(parent.join(path.file_name().unwrap_or_default()))
        });
        if let Ok(real) = real {
            self.chosen.lock().unwrap().push(real);
        }
    }

    pub(crate) fn check_notifications(&self) -> Result<(), String> {
        if self.notifications {
            return Ok(());
        }
        Err("notifications are not allowed: add Permissions::notifications()".into())
    }

    pub(crate) fn check_url(&self, url: &Url) -> Result<(), String> {
        let mut url = url.clone();
        // A WebSocket belongs to the same server
        let _ = match url.scheme() {
            "ws" => url.set_scheme("http"),
            "wss" => url.set_scheme("https"),
            _ => Ok(()),
        };
        let origin = url.origin().ascii_serialization();
        if matches!(url.scheme(), "http" | "https") && self.origins.contains(&origin) {
            return Ok(());
        }
        Err(format!(
            "network access to {origin} is not allowed: add .permissions(Permissions::none().network({origin:?}))"
        ))
    }

    pub(crate) fn check_program(&self, program: &str) -> Result<(), String> {
        if self.programs.iter().any(|p| p == program) {
            return Ok(());
        }
        Err(format!(
            "running {program:?} is not allowed: add Permissions::run({program:?})"
        ))
    }

    pub(crate) fn check_link(&self, url: &Url) -> Result<(), String> {
        if self.links && matches!(url.scheme(), "http" | "https" | "mailto") {
            return Ok(());
        }
        Err(format!(
            "opening {url} is not allowed: add Permissions::open_links()"
        ))
    }

    pub(crate) fn check_read(&self, path: &Path) -> Result<PathBuf, String> {
        let real = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.check_path(&self.read, real, path, "reading", "read")
    }

    pub(crate) fn check_write(&self, path: &Path) -> Result<PathBuf, String> {
        // The file may not exist yet, but its folder must
        let real = path.canonicalize().or_else(|_| {
            // A dangling link would be followed out of the folder by the write
            if path.is_symlink() {
                return Err(std::io::Error::other("is a broken link"));
            }
            let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            Ok(parent.canonicalize()?.join(name))
        });
        let real = real.map_err(|e: std::io::Error| format!("{}: {e}", path.display()))?;
        self.check_path(&self.write, real, path, "writing", "write")
    }

    /// `real` has no links or `..` left, so a prefix test is enough
    fn check_path(
        &self,
        allowed: &[PathBuf],
        real: PathBuf,
        path: &Path,
        what: &str,
        method: &str,
    ) -> Result<PathBuf, String> {
        if allowed
            .iter()
            .filter_map(|dir| dir.canonicalize().ok())
            .any(|dir| real.starts_with(dir))
            || self
                .chosen
                .lock()
                .unwrap()
                .iter()
                .any(|p| real.starts_with(p))
        {
            return Ok(real);
        }
        Err(format!(
            "{what} {} is not allowed: add Permissions::{method}(folder)",
            path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_denied_by_default() {
        let p = Permissions::none();
        assert!(
            p.check_url(&Url::parse("https://example.com/").unwrap())
                .is_err()
        );
        assert!(
            p.check_link(&Url::parse("https://example.com/").unwrap())
                .is_err()
        );
        assert!(p.check_program("ls").is_err());
        assert!(p.check_read(Path::new("/etc/hostname")).is_err());
        assert!(p.check_write(Path::new("/tmp/x")).is_err());
    }

    #[test]
    fn origins_are_compared_whole() {
        let p = Permissions::none().network("https://api.example.com");
        assert!(
            p.check_url(&Url::parse("https://api.example.com/v1?q").unwrap())
                .is_ok()
        );
        for url in [
            "http://api.example.com/",
            "https://api.example.com.evil.net/",
            "https://api.example.com:8443/",
        ] {
            assert!(p.check_url(&Url::parse(url).unwrap()).is_err(), "{url}");
        }
    }

    #[test]
    fn paths_cannot_escape_the_folder() {
        let root = std::env::temp_dir().join(format!("palmor-permissions-{}", std::process::id()));
        let inside = root.join("inside");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(root.join("secret"), "s").unwrap();
        std::fs::write(inside.join("ok"), "o").unwrap();
        let p = Permissions::none().read(&inside).write(&inside);
        assert!(p.check_read(&inside.join("ok")).is_ok());
        assert!(p.check_read(&inside.join("../secret")).is_err());
        assert!(p.check_write(&inside.join("new")).is_ok());
        assert!(p.check_write(&inside.join("../new")).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secret"), inside.join("link")).unwrap();
            std::os::unix::fs::symlink(root.join("missing"), inside.join("dangling")).unwrap();
            assert!(p.check_read(&inside.join("link")).is_err());
            assert!(p.check_write(&inside.join("link")).is_err());
            assert!(p.check_write(&inside.join("dangling")).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
