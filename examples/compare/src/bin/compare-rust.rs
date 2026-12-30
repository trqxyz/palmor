//! `compare-rust counter|todo|table|anim`: the same pages without scripts, the logic is in Rust

use palmor::{App, Cx, Element};
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

fn main() -> Result<(), palmor::Error> {
    let app = std::env::args().nth(1).unwrap_or_default();
    match app.as_str() {
        "todo" => todo(),
        "table" => table(),
        "table-list" => table_list(),
        "anim" => page(include_str!("../../../../bench/apps/web/anim.html")),
        "counter" => counter(),
        _ => panic!("unknown app {app:?}"),
    }
    .run()
}

/// The page without its script
fn page(html: &str) -> App {
    App::new("compare-rust").html(html.split("<script").next().unwrap())
}

fn counter() -> App {
    let mut n = 0;
    page(include_str!("../../../../bench/apps/web/counter.html")).on("#inc", "click", move |cx| {
        n += 1;
        cx.query("#value").set_text(n);
    })
}

fn table() -> App {
    let mut n = 0;
    page(include_str!("../../../../bench/apps/web/table.html"))
        .ready(|cx| {
            let mut rows = String::new();
            for i in 0..10_000 {
                let state = if i % 3 == 0 { "waiting" } else { "ready" };
                let number = f64::from(i * 37 % 1000) / 10.0;
                let _ = write!(
                    rows,
                    "<tr><td>{i}</td><td>Item {i}</td><td>{number}</td><td>{state}</td></tr>"
                );
            }
            cx.query("#rows").set_html(&rows);
        })
        .on("#update", "click", move |cx| {
            n += 1;
            for (i, row) in cx.query_all("#rows > tr").enumerate() {
                if i % 10 == n % 10 {
                    let number = ((i * 37 + n) % 1000) as f64 / 10.0;
                    row.query("td:nth-child(3)").set_text(number);
                    row.set_class("changed", !row.has_class("changed"));
                }
            }
        })
}

/// The same table with only the rows in view
fn table_list() -> App {
    struct Item {
        number: f64,
        changed: bool,
    }
    let items: Vec<_> = (0..10_000)
        .map(|i| Item {
            number: f64::from(i * 37 % 1000) / 10.0,
            changed: false,
        })
        .collect();
    let items = Rc::new(RefCell::new(items));
    let list = Rc::new(RefCell::new(None));
    let (all, shown) = (items.clone(), list.clone());
    let mut n = 0;
    page(include_str!("../../../../bench/apps/web/table-list.html"))
        .ready(move |cx| {
            let items = all.clone();
            *shown.borrow_mut() = Some(cx.query("#rows").list(10_000, move |i| {
                let Item { number, changed } = items.borrow()[i];
                let class = if changed { "changed" } else { "" };
                let state = if i % 3 == 0 { "waiting" } else { "ready" };
                format!("<tr class='{class}'><td>{i}</td><td>Item {i}</td><td>{number}</td><td>{state}</td></tr>")
            }));
        })
        .on("#update", "click", move |_| {
            n += 1;
            for (i, item) in items.borrow_mut().iter_mut().enumerate().skip(n % 10).step_by(10) {
                item.number = ((i * 37 + n) % 1000) as f64 / 10.0;
                item.changed = !item.changed;
            }
            if let Some(list) = &*list.borrow() {
                list.refresh();
            }
        })
}

struct Todo {
    id: u32,
    title: String,
    done: bool,
}

struct Todos {
    items: Vec<Todo>,
    next_id: u32,
    filter: String,
}

impl Todos {
    fn add(&mut self, title: String) {
        let id = self.next_id;
        self.next_id += 1;
        let done = false;
        self.items.push(Todo { id, title, done });
    }

    fn render(&self, cx: &Cx) {
        let mut list = String::new();
        for t in &self.items {
            if self.filter != "all" && t.done != (self.filter == "completed") {
                continue;
            }
            let (class, checked) = if t.done {
                ("done", "checked")
            } else {
                ("", "")
            };
            let _ = write!(
                list,
                "<li data-id={} class='{class}'><input type=checkbox {checked}><label>{}</label><button>\u{d7}</button></li>",
                t.id,
                Element::escape(&t.title)
            );
        }
        cx.query("#list").set_html(&list);
        let left = self.items.iter().filter(|t| !t.done).count();
        cx.query("#left").set_text(format!("{left} items left"));
        for button in cx.query_all("[data-filter]") {
            let selected = button.attr("data-filter").as_ref() == Some(&self.filter);
            button.set_class("selected", selected);
        }
    }
}

fn todo() -> App {
    let mut todos = Todos {
        items: Vec::new(),
        next_id: 0,
        filter: "all".into(),
    };
    for i in 0..12 {
        todos.add(format!("Task {i}"));
    }
    let todos = Rc::new(RefCell::new(todos));
    // A handler changes the list and draws it again
    let update = |f: fn(&mut Todos, &Cx)| {
        let todos = todos.clone();
        move |cx: &Cx| {
            let mut todos = todos.borrow_mut();
            f(&mut todos, cx);
            todos.render(cx);
        }
    };
    fn id(cx: &Cx) -> Option<u32> {
        cx.target().closest("li").attr("data-id")?.parse().ok()
    }
    page(include_str!("../../../../bench/apps/web/todo.html"))
        .ready(update(|_, _| {}))
        .on(
            "#all",
            "click",
            update(|todos, _| {
                let done = todos.items.iter().any(|t| !t.done);
                todos.items.iter_mut().for_each(|t| t.done = done);
            }),
        )
        .on(
            "#new",
            "keydown",
            update(|todos, cx| {
                let title = cx.target().value().trim().to_string();
                if cx.key().as_deref() == Some("Enter") && !title.is_empty() {
                    todos.add(title);
                    cx.target().set_value("");
                }
            }),
        )
        .on(
            "#list button",
            "click",
            update(|todos, cx| {
                let id = id(cx);
                todos.items.retain(|t| Some(t.id) != id);
            }),
        )
        .on(
            "#list input",
            "change",
            update(|todos, cx| {
                let (id, done) = (id(cx), cx.target().checked());
                todos
                    .items
                    .iter_mut()
                    .filter(|t| Some(t.id) == id)
                    .for_each(|t| t.done = done);
            }),
        )
        .on(
            "[data-filter]",
            "click",
            update(|todos, cx| {
                todos.filter = cx.current().attr("data-filter").unwrap_or_default();
            }),
        )
        .on(
            "#clear",
            "click",
            update(|todos, _| todos.items.retain(|t| !t.done)),
        )
}
