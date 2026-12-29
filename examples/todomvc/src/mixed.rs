//! Data in Rust, page in JavaScript (`ui/mixed.js`)

use crate::model::Todos;
use palmor::{App, AppHandle, State, command, json};
use std::sync::Mutex;

type Shared = State<Mutex<Todos>>;

fn change<T>(app: &AppHandle, todos: &Shared, f: impl FnOnce(&mut Todos) -> T) -> T {
    let mut todos = todos.lock().unwrap();
    let result = f(&mut todos);
    app.emit(
        "changed",
        json!({ "todos": todos.items, "left": todos.left() }),
    );
    result
}

#[command]
fn add(app: AppHandle, todos: Shared, title: String) -> bool {
    change(&app, &todos, |t| t.add(&title))
}
#[command]
fn rename(app: AppHandle, todos: Shared, id: u32, title: String) {
    change(&app, &todos, |t| t.rename(id, &title))
}
#[command]
fn set_done(app: AppHandle, todos: Shared, id: u32, done: bool) {
    change(&app, &todos, |t| t.set_done(id, done))
}
#[command]
fn set_all(app: AppHandle, todos: Shared, done: bool) {
    change(&app, &todos, |t| t.set_all(done))
}
#[command]
fn remove(app: AppHandle, todos: Shared, id: u32) {
    change(&app, &todos, |t| t.remove(id))
}
#[command]
fn clear_completed(app: AppHandle, todos: Shared) {
    change(&app, &todos, Todos::clear_completed)
}

pub fn app() -> App {
    crate::base()
        .script("mixed.js")
        .manage(Mutex::new(Todos::default()))
        .commands(palmor::commands![
            add,
            rename,
            set_done,
            set_all,
            remove,
            clear_completed
        ])
}
