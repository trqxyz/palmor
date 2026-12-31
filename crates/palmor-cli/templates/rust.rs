// No console window next to the app on Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use palmor::{App, Window, assets};

fn main() -> Result<(), palmor::Error> {
    App::new("com.example.{{name}}")
        .window(Window::new("{{title}}").size(480, 360).remember_size())
        .assets(assets!("ui"))
        .on("#form", "submit", |cx| {
            cx.prevent_default();
            let name = cx.query("#name").value();
            cx.query("#greeting").set_text(format!("Hello, {name}!"));
        })
        .run()
}
