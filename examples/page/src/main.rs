//! Opens an HTML file in a window: `page <file.html>`.
//! With `BENCH_FRAMES=<path>` the duration of every redraw is written there.

fn main() -> Result<(), palmor::Error> {
    let path = std::env::args().nth(1).expect("usage: page <file.html>");
    let html = std::fs::read_to_string(path).expect("the page can be read");
    palmor::App::new("page").html(html).run()
}
