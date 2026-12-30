//! `palmor build`: a `.deb` for Debian and Ubuntu, and a `.tar.gz` to unpack into `~/.local`.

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
    let glibc = newest_glibc(&program);
    let files = files(&app, program)?;
    let dist = app.folder.join("dist");
    fs::create_dir_all(&dist).map_err(show(&dist))?;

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
        let path = dist.join(name);
        fs::write(&path, &bytes).map_err(show(&path))?;
        println!("{:>7.1} MB  {}", bytes.len() as f64 / 1e6, path.display());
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
