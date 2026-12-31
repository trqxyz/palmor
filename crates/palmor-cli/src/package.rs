//! `palmor build`. Linux: a `.deb` for Debian and Ubuntu, and a `.tar.gz` to unpack into
//! `~/.local`. macOS: an app in a `.zip`. Windows: the program in a `.zip`.

use flate2::{Compression, write::GzEncoder};
use serde::Deserialize;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `[package.metadata.palmor]`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// The same as in `App::new`: it connects the window with its menu entry
    id: String,
    name: String,
    /// SVG or PNG
    icon: PathBuf,
    #[serde(default)]
    categories: Vec<String>,
    /// The program, when the package has several
    bin: Option<String>,
}

struct App {
    settings: Settings,
    package: String,
    version: String,
    description: String,
    author: String,
    folder: PathBuf,
    program: PathBuf,
}

/// A file of the package: its path under `/usr` or `~/.local`, its mode and content
type File = (String, u32, Vec<u8>);

fn show<E: std::fmt::Display>(path: &Path) -> impl FnOnce(E) -> String {
    move |error| format!("{}: {error}", path.display())
}

pub fn build(cargo: &[String]) -> Result<(), String> {
    let app = compile(cargo)?;
    let program = fs::read(&app.program).map_err(show(&app.program))?;
    let dist = app.folder.join("dist");
    fs::create_dir_all(&dist).map_err(show(&dist))?;
    let save = |name: String, bytes: &[u8]| {
        let path = dist.join(name);
        fs::write(&path, bytes).map_err(show(&path))?;
        println!("{:>7.1} MB  {}", bytes.len() as f64 / 1e6, path.display());
        Ok::<_, String>(())
    };
    let system = std::env::consts::OS;
    if system != "linux" {
        let files = match system {
            "macos" => bundle(&app, program)?,
            _ => vec![(format!("{}.exe", app.settings.name), 0o755, program)],
        };
        let arch = std::env::consts::ARCH;
        let name = format!("{}_{}_{system}-{arch}.zip", app.package, app.version);
        return save(name, &crate::zip::pack(&files)?);
    }

    let glibc = newest_glibc(&program);
    let files = files(&app, program)?;
    let base = format!("{}_{}", app.package, app.version);
    let (deb_arch, arch) = (debian_arch()?, std::env::consts::ARCH);
    let outputs = [
        (
            format!("{base}_{deb_arch}.deb"),
            deb(&app, &files, deb_arch, glibc)?,
        ),
        (format!("{base}_linux-{arch}.tar.gz"), archive(&files, "")?),
    ];
    for (name, bytes) in outputs {
        save(name, &bytes)?;
    }
    println!("Unpack the .tar.gz into ~/.local to install it for one user.");
    if let Some((major, minor)) = glibc {
        println!(
            "Runs on Linux with glibc {major}.{minor} or newer: build on the oldest system you support."
        );
    }
    Ok(())
}

fn compile(cargo: &[String]) -> Result<App, String> {
    #[derive(Deserialize)]
    struct Metadata {
        packages: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        id: String,
        name: String,
        version: String,
        description: Option<String>,
        authors: Vec<String>,
        manifest_path: PathBuf,
        metadata: Option<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Built {
        package_id: Option<String>,
        target: Option<Target>,
        executable: Option<PathBuf>,
    }
    #[derive(Deserialize)]
    struct Target {
        name: String,
    }

    // Cargo says itself which packages it builds here and where the programs are
    let output = Command::new("cargo")
        .args([
            "build",
            "--release",
            "--message-format=json-render-diagnostics",
            // A quarter smaller. Takes a minute longer, so the app does not do it for every
            // `cargo build --release`.
            "--config=profile.release.lto='fat'",
            "--config=profile.release.codegen-units=1",
        ])
        .args(cargo)
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    if !output.status.success() {
        return Err("the build failed".into());
    }
    let programs: Vec<(String, String, PathBuf)> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Built>(line).ok())
        .filter_map(|b| Some((b.package_id?, b.target?.name, b.executable?)))
        .collect();

    let output = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version=1"])
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    let metadata: Metadata =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    for package in metadata.packages {
        let Some(settings) = package.metadata.as_ref().and_then(|m| m.get("palmor")) else {
            continue;
        };
        let settings: Settings = serde_json::from_value(settings.clone())
            .map_err(|e| format!("[package.metadata.palmor]: {e}"))?;
        let mut mine = programs
            .iter()
            .filter(|p| p.0 == package.id && settings.bin.as_ref().is_none_or(|name| *name == p.1));
        let program = match (mine.next(), mine.next()) {
            (Some(program), None) => program.2.clone(),
            (None, _) => continue,
            _ => {
                return Err(
                    "there are several programs: set `bin` in [package.metadata.palmor]".into(),
                );
            }
        };
        return Ok(App {
            folder: package.manifest_path.parent().unwrap().into(),
            description: package.description.unwrap_or_else(|| settings.name.clone()),
            author: package
                .authors
                .into_iter()
                .next()
                .unwrap_or_else(|| "unknown".into()),
            package: package.name.replace('_', "-"),
            version: package.version,
            program,
            settings,
        });
    }
    Err("no package that was built has a [package.metadata.palmor] section in Cargo.toml".into())
}

fn files(app: &App, program: Vec<u8>) -> Result<Vec<File>, String> {
    let Settings {
        id,
        name,
        icon,
        categories,
        ..
    } = &app.settings;
    // They become lines of the menu entry
    for text in [id, name, &app.description] {
        if text.contains(['\n', '\r']) {
            return Err(format!("{text:?} has to be one line"));
        }
    }
    let path = app.folder.join(icon);
    let picture = fs::read(&path).map_err(show(&path))?;
    let icon = match icon.extension().and_then(|e| e.to_str()) {
        Some("svg") => format!("share/icons/hicolor/scalable/apps/{id}.svg"),
        Some("png") => {
            let size = png_size(&picture).ok_or("the icon is not a PNG file")?;
            format!("share/icons/hicolor/{size}x{size}/apps/{id}.png")
        }
        _ => return Err("the icon has to be an SVG or PNG file".into()),
    };
    let list: String = categories.iter().map(|c| format!("{c};")).collect();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nComment={}\nExec={} %F\nIcon={id}\n\
         Categories={list}\nStartupWMClass={id}\nTerminal=false\n",
        app.description, app.package
    );
    Ok(vec![
        (format!("bin/{}", app.package), 0o755, program),
        (
            format!("share/applications/{id}.desktop"),
            0o644,
            entry.into_bytes(),
        ),
        (icon, 0o644, picture),
    ])
}

/// `Name.app` for macOS
fn bundle(app: &App, program: Vec<u8>) -> Result<Vec<File>, String> {
    let Settings { id, name, icon, .. } = &app.settings;
    let text = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let keys = [
        ("CFBundleIdentifier", id.as_str()),
        ("CFBundleName", name),
        ("CFBundleDisplayName", name),
        ("CFBundleExecutable", &app.package),
        ("CFBundleIconFile", "icon"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", &app.version),
        ("CFBundleVersion", &app.version),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("LSMinimumSystemVersion", "11.0"),
    ];
    let keys: String = keys
        .iter()
        .map(|(key, value)| format!("  <key>{key}</key><string>{}</string>\n", text(value)))
        .collect();
    let list = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST \
         1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n\
         <dict>\n{keys}  <key>NSHighResolutionCapable</key><true/>\n</dict>\n</plist>\n"
    );
    let path = app.folder.join(icon);
    let picture = fs::read(&path).map_err(show(&path))?;
    let icon = icns(&picture).map_err(show(&path))?;
    let inside = |path: &str| format!("{name}.app/Contents/{path}");
    Ok(vec![
        (inside("Info.plist"), 0o644, list.into_bytes()),
        (inside(&format!("MacOS/{}", app.package)), 0o755, program),
        (inside("Resources/icon.icns"), 0o644, icon),
    ])
}

/// An icon for macOS: PNG pictures of the sizes it knows
fn icns(picture: &[u8]) -> Result<Vec<u8>, String> {
    const SIZES: [(u32, &[u8; 4]); 4] = [
        (128, b"ic07"),
        (256, b"ic08"),
        (512, b"ic09"),
        (1024, b"ic10"),
    ];
    let mut pictures = Vec::new();
    if let Some(size) = png_size(picture) {
        let known = SIZES.iter().find(|s| s.0 == size);
        let (_, kind) = known.ok_or("macOS needs a PNG with 128, 256, 512 or 1024 pixels")?;
        pictures.push((kind, picture.to_vec()));
    } else {
        let svg = resvg::usvg::Tree::from_data(picture, &Default::default(), &Default::default());
        let svg = svg.map_err(|e| format!("the icon is neither a square PNG nor SVG: {e}"))?;
        for (size, kind) in &SIZES {
            let mut pixels = resvg::tiny_skia::Pixmap::new(*size, *size).unwrap();
            let (x, y) = (svg.size().width(), svg.size().height());
            let scale = *size as f32 / x.max(y);
            let middle = |side: f32| (*size as f32 - side * scale) / 2.0;
            let place = resvg::tiny_skia::Transform::from_scale(scale, scale)
                .post_translate(middle(x), middle(y));
            resvg::render(&svg, place, &mut pixels.as_mut());
            pictures.push((kind, pixels.encode_png().map_err(|e| e.to_string())?));
        }
    }
    let size: usize = pictures.iter().map(|p| p.1.len() + 8).sum();
    let mut out = b"icns".to_vec();
    out.extend((size as u32 + 8).to_be_bytes());
    for (kind, png) in pictures {
        out.extend(*kind);
        out.extend((png.len() as u32 + 8).to_be_bytes());
        out.extend(png);
    }
    Ok(out)
}

/// The side of a square PNG
fn png_size(png: &[u8]) -> Option<u32> {
    let header = png.strip_prefix(b"\x89PNG\r\n\x1a\n")?.get(8..16)?;
    let number = |at: usize| u32::from_be_bytes(header[at..at + 4].try_into().unwrap());
    (number(0) == number(4)).then(|| number(0))
}

fn debian_arch() -> Result<&'static str, String> {
    Ok(match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "riscv64" => "riscv64",
        other => return Err(format!("packages for {other} are not supported yet")),
    })
}

/// The newest version of the C library that the program asks for
fn newest_glibc(program: &[u8]) -> Option<(u32, u32)> {
    const NAME: &[u8] = b"GLIBC_";
    let starts =
        (0..program.len().saturating_sub(NAME.len())).filter(|&at| program[at..].starts_with(NAME));
    starts
        .filter_map(|at| {
            let rest = &program[at + NAME.len()..];
            let end = rest
                .iter()
                .position(|b| !b.is_ascii_digit() && *b != b'.')?;
            let mut numbers = std::str::from_utf8(&rest[..end]).ok()?.split('.');
            Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
        })
        .max()
}

/// A `.tar.gz` with every folder listed before its files, as `dpkg` expects
fn archive(files: &[File], prefix: &str) -> Result<Vec<u8>, String> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::best()));
    let mut folders = std::collections::BTreeSet::new();
    let mut add = |path: &str, mode: u32, bytes: Option<&[u8]>| {
        let mut header = tar::Header::new_gnu();
        header.set_mode(mode);
        header.set_size(bytes.map_or(0, |b| b.len() as u64));
        header.set_entry_type(match bytes {
            Some(_) => tar::EntryType::Regular,
            None => tar::EntryType::Directory,
        });
        tar.append_data(&mut header, path, bytes.unwrap_or_default())
            .map_err(|e| format!("{path}: {e}"))
    };
    for (path, mode, bytes) in files {
        let path = format!("{prefix}{path}");
        for (at, _) in path.match_indices('/') {
            if folders.insert(path[..at].to_string()) {
                add(&format!("{}/", &path[..at]), 0o755, None)?;
            }
        }
        add(&path, *mode, Some(bytes))?;
    }
    tar.into_inner()
        .and_then(|gz| gz.finish())
        .map_err(|e| e.to_string())
}

/// An `ar` archive with three files: the format version, the description and the content
fn deb(
    app: &App,
    files: &[File],
    arch: &str,
    glibc: Option<(u32, u32)>,
) -> Result<Vec<u8>, String> {
    let size = files
        .iter()
        .map(|f| f.2.len())
        .sum::<usize>()
        .div_ceil(1024);
    let libc = glibc.map_or("libc6".into(), |(a, b)| format!("libc6 (>= {a}.{b})"));
    let control = format!(
        "Package: {}\nVersion: {}\nArchitecture: {arch}\nMaintainer: {}\nInstalled-Size: {size}\n\
         Depends: {libc}, libfontconfig1, libwayland-client0, libxkbcommon0\nSection: misc\n\
         Priority: optional\nDescription: {}\n",
        app.package, app.version, app.author, app.description
    );
    let control = archive(&[("control".into(), 0o644, control.into_bytes())], "")?;
    let data = archive(files, "usr/")?;
    let mut out = b"!<arch>\n".to_vec();
    let parts: [(&str, &[u8]); 3] = [
        ("debian-binary", b"2.0\n"),
        ("control.tar.gz", &control),
        ("data.tar.gz", &data),
    ];
    for (name, bytes) in parts {
        writeln!(
            out,
            "{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`",
            0,
            0,
            0,
            100644,
            bytes.len()
        )
        .unwrap();
        out.extend_from_slice(bytes);
        if bytes.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_newest_glibc() {
        let program = b"\0GLIBC_2.9\0GLIBC_2.34\0GLIBC_PRIVATE\0GLIBC_2.4\0";
        assert_eq!(newest_glibc(program), Some((2, 34)));
        assert_eq!(newest_glibc(b"static"), None);
    }

    #[test]
    fn makes_an_app_for_macos() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(
            folder.path().join("icon.svg"),
            include_str!("../templates/icon.svg"),
        )
        .unwrap();
        let app = App {
            settings: Settings {
                id: "com.example.notes".into(),
                name: "Notes & more".into(),
                icon: "icon.svg".into(),
                categories: vec![],
                bin: None,
            },
            package: "notes".into(),
            version: "1.2.3".into(),
            description: "Notes".into(),
            author: "Ada".into(),
            folder: folder.path().into(),
            program: "notes".into(),
        };
        let files = bundle(&app, b"program".repeat(100)).unwrap();
        let list = String::from_utf8_lossy(&files[0].2);
        assert!(list.contains("<string>Notes &amp; more</string>"));
        assert!(files[2].2.starts_with(b"icns"));

        // The usual tool can read it, where there is one
        let zip = folder.path().join("app.zip");
        fs::write(&zip, crate::zip::pack(&files).unwrap()).unwrap();
        let unpack = Command::new("unzip")
            .arg("-q")
            .arg(&zip)
            .current_dir(folder.path())
            .status();
        if let Ok(status) = unpack {
            assert!(status.success());
            for (path, _, bytes) in &files {
                assert_eq!(&fs::read(folder.path().join(path)).unwrap(), bytes);
            }
        }
    }

    #[test]
    fn packs_folders_before_files() {
        let files = [
            ("bin/app".into(), 0o755, b"program".to_vec()),
            ("share/icons/app.svg".into(), 0o644, b"<svg/>".to_vec()),
        ];
        let bytes = archive(&files, "usr/").unwrap();
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(&bytes[..]));
        let names: Vec<_> = tar
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect();
        let expected = [
            "usr/",
            "usr/bin/",
            "usr/bin/app",
            "usr/share/",
            "usr/share/icons/",
            "usr/share/icons/app.svg",
        ];
        assert_eq!(names, expected);
    }
}
