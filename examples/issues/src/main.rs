//! An issue tracker with 10,000 entries. `list()` creates only the rows in view, so the search
//! answers at every key

use palmor::{App, Window, assets};

fn main() -> Result<(), palmor::Error> {
    App::new("dev.palmor.issues")
        .window(Window::new("Issues").size(900, 600))
        .assets(assets!("ui"))
        .script("app.js")
        .run()
}
