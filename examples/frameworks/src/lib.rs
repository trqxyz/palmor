//! A component app with state, effects, context, controlled inputs and a Rust command

use palmor::{App, Window};

#[palmor::command]
fn add(a: i64, b: i64) -> i64 {
    a + b
}

/// `name` is `react` or `preact`. The bundles are built by `js/build.mjs`.
pub fn app(name: &str) -> App {
    App::new("dev.palmor.frameworks")
        .window(Window::new("Tasks"))
        .assets(palmor::assets!("ui"))
        .script(&format!("{name}.js"))
        .commands(palmor::commands![add])
}
