// No console window next to the app on Windows
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use palmor::{App, Window, assets};

// Called from JavaScript: `await invoke("greet", { name: "Ada" })`
#[palmor::command]
fn greet(name: String) -> String {
    format!("Hello, {name}! This text comes from Rust.")
}

fn main() -> Result<(), palmor::Error> {
    App::new("com.example.{{name}}")
        .window(Window::new("{{title}}").size(480, 360).remember_size())
        .assets(assets!("ui"))
        .script("app.js")
        .commands(palmor::commands![greet])
        .run()
}
