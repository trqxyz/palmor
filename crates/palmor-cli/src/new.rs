//! `palmor new`

use std::fs;
use std::path::Path;

const REPOSITORY: &str = "https://github.com/trqxyz/palmor";
/// Libraries with fixes that are not released yet. Cargo reads patches only from the app itself.
const PATCHES: [&str; 7] = [
    "anyrender_vello_cpu",
    "fontique",
    "parley",
    "softbuffer_window_renderer",
    "stylo",
    "taffy",
    "vello_cpu",
];

pub fn create(folder: &Path, rust: bool, engine: Option<&Path>) -> Result<(), String> {
    let name = folder
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("the folder needs a name")?;
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_');
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) || !name.chars().all(valid) {
        return Err(format!(
            "{name:?} cannot be the name of an app: use small letters, digits, `-` and `_`"
        ));
    }
    if folder
        .read_dir()
        .is_ok_and(|mut files| files.next().is_some())
    {
        return Err(format!("{} is not empty", folder.display()));
    }
    let engine = match engine {
        Some(path) => {
            let path = path
                .canonicalize()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            if !path.join("crates/palmor/Cargo.toml").is_file() {
                return Err(format!("{} is not a copy of palmor", path.display()));
            }
            Some(path)
        }
        None => None,
    };
    // How Cargo finds a crate of the repository
    let source = |inside: &str| match &engine {
        Some(path) => format!("path = {:?}", path.join(inside).to_string_lossy()),
        None => format!("git = \"{REPOSITORY}\""),
    };
    let patches: String = PATCHES
        .iter()
        .map(|name| format!("{name} = {{ {} }}\n", source(&format!("vendor/{name}"))))
        .collect();
    let title = title(name);
    let fill = |text: &str| {
        text.replace("{{name}}", name)
            .replace("{{title}}", &title)
            .replace("{{palmor}}", &source("crates/palmor"))
            .replace("{{patches}}", &patches)
    };
    let js = !rust;
    let files = [
        (
            "Cargo.toml",
            include_str!("../templates/Cargo.toml.txt"),
            true,
        ),
        (".gitignore", "/target/\n/dist/\n", true),
        ("icon.svg", include_str!("../templates/icon.svg"), true),
        (
            "ui/index.html",
            include_str!("../templates/index.html"),
            true,
        ),
        ("ui/style.css", include_str!("../templates/style.css"), true),
        ("src/main.rs", include_str!("../templates/js.rs"), js),
        ("ui/app.js", include_str!("../templates/app.js"), js),
        (
            "ui/palmor.d.ts",
            include_str!("../templates/palmor.d.ts"),
            js,
        ),
        ("src/main.rs", include_str!("../templates/rust.rs"), rust),
    ];
    for (path, text, wanted) in files {
        if wanted {
            let path = folder.join(path);
            let write = || {
                fs::create_dir_all(path.parent().unwrap())?;
                fs::write(&path, fill(text))
            };
            write().map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// `my-notes` → `My notes`
fn title(name: &str) -> String {
    let mut title = name.replace(['-', '_'], " ");
    title[..1].make_ascii_uppercase();
    title
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_both_kinds() {
        for rust in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("my-notes");
            create(&app, rust, None).unwrap();
            let read = |path: &str| fs::read_to_string(app.join(path)).unwrap();
            let manifest = read("Cargo.toml");
            assert!(manifest.contains("name = \"my-notes\""), "{manifest}");
            assert!(manifest.contains(&format!("stylo = {{ git = \"{REPOSITORY}\" }}")));
            assert!(read("src/main.rs").contains("Window::new(\"My notes\")"));
            assert_eq!(app.join("ui/app.js").exists(), !rust);
            for path in ["Cargo.toml", "src/main.rs", "ui/index.html"] {
                assert!(!read(path).contains("{{"), "{path}");
            }
            assert!(create(&app, rust, None).unwrap_err().contains("not empty"));
        }
        assert!(create("Bad Name".as_ref(), false, None).is_err());
    }

    /// Cargo ignores the patches of dependencies, so a new app has to repeat all of ours
    #[test]
    fn knows_all_patches() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");
        let root = fs::read_to_string(root).unwrap();
        let (_, patches) = root.split_once("[patch.crates-io]\n").unwrap();
        let mut names: Vec<_> = patches
            .lines()
            .filter_map(|line| Some(line.split_once(" = ")?.0))
            .collect();
        names.sort_unstable();
        assert_eq!(names, PATCHES);
    }
}
