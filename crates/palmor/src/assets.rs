use std::borrow::Cow;
use std::path::PathBuf;

/// The files of the UI, made by [`palmor::assets!`](crate::assets!)
#[derive(Clone, Copy)]
pub struct Assets {
    root: &'static str,
    embedded: &'static [(&'static str, &'static [u8])],
    /// Made by [`Assets::folder`]
    run_time: bool,
}

impl Assets {
    #[doc(hidden)]
    pub const fn __new(
        root: &'static str,
        embedded: &'static [(&'static str, &'static [u8])],
    ) -> Self {
        Self {
            root,
            embedded,
            run_time: false,
        }
    }

    /// Files that are read from a folder at run time, also in release builds
    pub fn folder(path: impl Into<String>) -> Self {
        Self {
            root: Box::leak(path.into().into_boxed_str()),
            embedded: &[],
            run_time: true,
        }
    }

    /// The folder that is watched while developing, to reload the page after a change
    pub(crate) fn dev_dir(&self) -> Option<PathBuf> {
        (cfg!(debug_assertions) && !self.run_time).then(|| PathBuf::from(self.root))
    }

    pub(crate) fn get(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        let path = path.trim_start_matches('/');
        if cfg!(debug_assertions) || self.run_time {
            let dir = PathBuf::from(self.root);
            // Never leave the folder, whatever the URL says
            if path.split('/').any(|part| part == "..") {
                return None;
            }
            return std::fs::read(dir.join(path)).ok().map(Cow::Owned);
        }
        let index = self
            .embedded
            .binary_search_by(|(name, _)| (*name).cmp(path))
            .ok()?;
        Some(Cow::Borrowed(self.embedded[index].1))
    }
}

/// The path and modification time of every file, to notice changes
pub(crate) fn fingerprint(dir: &std::path::Path) -> Vec<(PathBuf, Option<std::time::SystemTime>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.metadata() {
                Ok(meta) if meta.is_dir() => todo.push(path),
                Ok(meta) => out.push((path, meta.modified().ok())),
                Err(_) => {}
            }
        }
    }
    out.sort();
    out
}
