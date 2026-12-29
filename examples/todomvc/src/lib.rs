//! The same TodoMVC three times. All three share `ui/index.html` and `ui/style.css`.

mod model;
pub mod rust;

#[cfg(feature = "js")]
pub mod mixed;

use palmor::{App, Window};

fn base() -> App {
    App::new("dev.palmor.todomvc")
        .window(Window::new("Todos").size(800, 600))
        .assets(palmor::assets!("ui"))
}

/// All logic in `ui/todo.js`
#[cfg(feature = "js")]
pub fn js() -> App {
    base().script("todo.js")
}
