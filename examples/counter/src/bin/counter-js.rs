use palmor::{App, Window, assets};

fn main() -> Result<(), palmor::Error> {
    App::new("com.example.counter")
        .window(Window::new("Counter").size(420, 300))
        .assets(assets!("ui"))
        .script("counter.js")
        .run()
}
