//! No JavaScript at all

use crate::model::Todos;
use palmor::{App, Cx, Element};
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;

#[derive(Default)]
struct Ui {
    todos: Todos,
    filter: Filter,
    editing: Option<u32>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Active,
    Completed,
}

fn render(cx: &Cx, ui: &RefCell<Ui>) {
    let html = {
        let ui = ui.borrow();
        let mut html = String::new();
        for t in &ui.todos.items {
            if (ui.filter == Filter::Active && t.done)
                || (ui.filter == Filter::Completed && !t.done)
            {
                continue;
            }
            let (class, checked) = if t.done {
                ("done", "checked")
            } else {
                ("", "")
            };
            let title = Element::escape(&t.title);
            let _ = write!(html, r#"<li data-id="{}" class="{class}">"#, t.id);
            let _ = match ui.editing == Some(t.id) {
                true => write!(html, r#"<input class="edit" value="{title}"></li>"#),
                false => write!(
                    html,
                    r#"<input class="toggle" type="checkbox" {checked}><label>{title}</label><button class="destroy" aria-label="Delete">×</button></li>"#
                ),
            };
        }
        html
    };
    cx.query("#list").set_html(&html);
    cx.query(".edit").focus();

    let ui = ui.borrow();
    let (total, left) = (ui.todos.items.len(), ui.todos.left());
    cx.query("#app").set_class("empty", total == 0);
    cx.query("#toggle-all").set_checked(total > 0 && left == 0);
    cx.query("#count").set_text(format!(
        "{left} {} left",
        if left == 1 { "item" } else { "items" }
    ));
    cx.query("#clear")
        .set_style("visibility", if left < total { "" } else { "hidden" });
    let selected = match ui.filter {
        Filter::All => "all",
        Filter::Active => "active",
        Filter::Completed => "completed",
    };
    for link in cx.query_all("nav a") {
        link.set_class(
            "selected",
            link.attr("data-filter").as_deref() == Some(selected),
        );
    }
}

fn id(cx: &Cx) -> u32 {
    cx.current()
        .closest("li")
        .attr("data-id")
        .and_then(|id| id.parse().ok())
        .unwrap_or(0)
}

fn finish_edit(cx: &Cx, ui: &RefCell<Ui>, save: bool) {
    let Some(id) = ui.borrow_mut().editing.take() else {
        return;
    };
    if save {
        ui.borrow_mut().todos.rename(id, &cx.current().value());
    }
    render(cx, ui);
}

pub fn app() -> App {
    let ui = Rc::new(RefCell::new(Ui::default()));
    // Every handler changes the state and draws it
    let with = |f: fn(&Cx, &mut Ui)| {
        let ui = ui.clone();
        move |cx: &Cx| {
            f(cx, &mut ui.borrow_mut());
            render(cx, &ui);
        }
    };
    let (on_key, on_blur) = (ui.clone(), ui.clone());
    crate::base()
        .ready(with(|_, _| {}))
        .on(
            "#new",
            "keydown",
            with(|cx, ui| {
                if cx.key().as_deref() == Some("Enter") && ui.todos.add(&cx.current().value()) {
                    cx.current().set_value("");
                }
            }),
        )
        .on(
            "#toggle-all",
            "change",
            with(|cx, ui| ui.todos.set_all(cx.current().checked())),
        )
        .on("#clear", "click", with(|_, ui| ui.todos.clear_completed()))
        .on(
            "nav a",
            "click",
            with(|cx, ui| {
                ui.filter = match cx.current().attr("data-filter").as_deref() {
                    Some("active") => Filter::Active,
                    Some("completed") => Filter::Completed,
                    _ => Filter::All,
                }
            }),
        )
        .on(
            "li .toggle",
            "change",
            with(|cx, ui| ui.todos.set_done(id(cx), cx.current().checked())),
        )
        .on(
            "li .destroy",
            "click",
            with(|cx, ui| ui.todos.remove(id(cx))),
        )
        .on(
            "li label",
            "dblclick",
            with(|cx, ui| ui.editing = Some(id(cx))),
        )
        .on("li .edit", "keydown", move |cx| match cx.key().as_deref() {
            Some("Enter") => finish_edit(cx, &on_key, true),
            Some("Escape") => finish_edit(cx, &on_key, false),
            _ => {}
        })
        .on("li .edit", "focusout", move |cx| {
            finish_edit(cx, &on_blur, true)
        })
}
