//! Opens an HTML file in a window: `page <file.html>`.
//! With `BENCH_FRAMES=<path>` the duration of every redraw is written there.

use palmor::{App, Assets};
use std::path::Path;

fn main() -> Result<(), palmor::Error> {
    let path = std::env::args().nth(1).expect("usage: page <file.html>");
    let path = Path::new(&path);
    let name = path.file_name().expect("a file, not a folder");
    let folder = match path.parent() {
        Some(folder) if folder != Path::new("") => folder,
        _ => Path::new("."),
    };
    App::new("page")
        .assets(Assets::folder(folder.to_string_lossy()))
        .index(&name.to_string_lossy())
        .run()
}
