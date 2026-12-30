//! `compare-tauri counter|todo|table|anim`

use tauri::{WebviewUrl, WebviewWindowBuilder};

fn main() {
    let name = std::env::args().nth(1).unwrap_or("counter".into());
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App(format!("{name}.html").into()))
                .inner_size(800.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the app runs");
}
