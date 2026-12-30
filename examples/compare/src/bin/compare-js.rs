//! `compare-js counter|todo|table|anim`: the logic is in the pages, in JavaScript

fn main() -> Result<(), palmor::Error> {
    let app = std::env::args().nth(1).unwrap_or_default();
    let html = match app.as_str() {
        "todo" => include_str!("../../../../bench/apps/web/todo.html"),
        "table" => include_str!("../../../../bench/apps/web/table.html"),
        "table-list" => include_str!("../../../../bench/apps/web/table-list.html"),
        "anim" => include_str!("../../../../bench/apps/web/anim.html"),
        "counter" => include_str!("../../../../bench/apps/web/counter.html"),
        _ => panic!("unknown app {app:?}"),
    };
    palmor::App::new("compare-js").html(html).run()
}
