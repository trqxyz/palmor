//! `compare-slint counter|todo|table|anim`

use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::Cell;
use std::rc::Rc;

slint::include_modules!();

fn number(i: usize, n: usize) -> slint::SharedString {
    slint::format!("{}", ((i * 37 + n) % 1000) as f64 / 10.0)
}

fn table() -> Result<(), slint::PlatformError> {
    let window = TableWindow::new()?;
    let rows = Rc::new(VecModel::from_iter((0..10_000).map(|i| Row {
        number: slint::format!("{i}"),
        name: slint::format!("Item {i}"),
        value: number(i, 0),
        state: if i % 3 == 0 { "waiting" } else { "ready" }.into(),
        changed: false,
    })));
    window.set_rows(ModelRc::from(rows.clone()));
    let n = Cell::new(0);
    window.on_update(move || {
        n.set(n.get() + 1);
        for i in (n.get() % 10..rows.row_count()).step_by(10) {
            let mut row = rows.row_data(i).unwrap();
            row.value = number(i, n.get());
            row.changed = !row.changed;
            rows.set_row_data(i, row);
        }
    });
    window.run()
}

fn todo() -> Result<(), slint::PlatformError> {
    let window = TodoWindow::new()?;
    let todo = |title: slint::SharedString| Todo { title, done: false };
    let todos = Rc::new(VecModel::from_iter((0..12).map(|i| todo(slint::format!("Task {i}")))));
    window.set_todos(ModelRc::from(todos.clone()));
    let count = {
        let (window, todos) = (window.as_weak(), todos.clone());
        move || window.unwrap().set_left(todos.iter().filter(|t| !t.done).count() as i32)
    };
    count();
    window.on_toggle_all({
        let (todos, count) = (todos.clone(), count.clone());
        move || {
            let done = todos.iter().any(|t| !t.done);
            for i in 0..todos.row_count() {
                let title = todos.row_data(i).unwrap().title;
                todos.set_row_data(i, Todo { title, done });
            }
            count();
        }
    });
    window.on_add({
        let (todos, count) = (todos.clone(), count.clone());
        move |title| {
            if !title.trim().is_empty() {
                todos.push(todo(title.trim().into()));
                count();
            }
        }
    });
    window.on_set_done({
        let (todos, count) = (todos.clone(), count.clone());
        move |i, done| {
            let title = todos.row_data(i as usize).unwrap().title;
            todos.set_row_data(i as usize, Todo { title, done });
            count();
        }
    });
    window.on_remove({
        let (todos, count) = (todos.clone(), count.clone());
        move |i| {
            todos.remove(i as usize);
            count();
        }
    });
    window.on_clear_completed(move || {
        todos.set_vec(todos.iter().filter(|t| !t.done).collect::<Vec<_>>());
        count();
    });
    window.run()
}

fn main() -> Result<(), slint::PlatformError> {
    match std::env::args().nth(1).as_deref() {
        Some("todo") => todo(),
        Some("table") => table(),
        Some("anim") => AnimWindow::new()?.run(),
        _ => CounterWindow::new()?.run(),
    }
}
