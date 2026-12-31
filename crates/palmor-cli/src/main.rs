//! `palmor`: create, check and package apps.

mod new;
mod package;
mod zip;

use std::process::{Command, ExitCode};

const HELP: &str = "\
palmor: desktop apps with HTML and CSS, without a WebView

  palmor new <folder> [--rust]       create an app, with the logic in JavaScript or in Rust
  palmor check [--shot <file.png>]   run the app without a window and report errors
  palmor build                       package the app for this system: .deb and .tar.gz on Linux,
                                     an .app in a .zip on macOS, a .zip on Windows

To develop, use `cargo run`: the window reloads when a file in `ui/` changes.
`new` takes `--engine <folder>` to use a local copy of the palmor repository.
`check` and `build` pass what follows `--` to cargo.";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let cargo = match args.iter().position(|a| a == "--") {
        Some(at) => args.split_off(at).split_off(1),
        None => Vec::new(),
    };
    let result = match args.first().map(String::as_str) {
        Some("new") => new(&args[1..]),
        Some("check") => check(&args[1..], &cargo),
        Some("build") if args.len() == 1 => package::build(&cargo),
        Some("--version" | "-V") => {
            println!("palmor {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        None | Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(_) => Err(format!("cannot understand {:?}\n\n{HELP}", args.join(" "))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn new(args: &[String]) -> Result<(), String> {
    let (mut folder, mut rust, mut engine) = (None, false, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--rust" => rust = true,
            "--engine" => engine = Some(args.next().ok_or("--engine needs a folder")?),
            option if option.starts_with('-') => return Err(format!("unknown option {option}")),
            _ if folder.is_some() => return Err("give one folder".into()),
            _ => folder = Some(arg),
        }
    }
    let folder = folder.ok_or("give the folder of the new app: palmor new my-app")?;
    new::create(folder.as_ref(), rust, engine.map(AsRef::as_ref))?;
    println!("Created {folder}. Start it with:\n\n  cd {folder}\n  cargo run\n");
    println!(
        "The first build compiles the engine and takes a few minutes, later ones about a second."
    );
    Ok(())
}

fn check(args: &[String], cargo: &[String]) -> Result<(), String> {
    let picture = match args {
        [] => "1",
        [option, file] if option == "--shot" => file,
        _ => return Err("usage: palmor check [--shot <file.png>]".into()),
    };
    let status = Command::new("cargo")
        .args(["run", "--quiet"])
        .args(cargo)
        .env("PALMOR_CHECK", picture)
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    match status.success() {
        true => Ok(()),
        false => Err("the check failed".into()),
    }
}
