//! One scenario for all three versions, driven by real pointer and keyboard events.

use blitz_dom::Document;
use blitz_test_harness::Harness;
use keyboard_types::{Key, NamedKey};
use palmor::{App, PalmorDocument};
use std::time::Duration;

struct Ui(Harness<PalmorDocument>);

impl Ui {
    fn new(app: App) -> Self {
        let mut ui = Ui(Harness::wrap(app.into_document()));
        ui.settle();
        ui
    }
    /// Let worker threads answer and the page redraw
    fn settle(&mut self) {
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(3));
            self.0.tick(0.016);
        }
        #[cfg(feature = "js")]
        assert_eq!(self.0.doc.take_errors(), Vec::<String>::new());
    }
    fn click(&mut self, selector: &str) {
        self.0.click(selector);
        self.settle();
        // Separate clicks must not add up to a double click
        self.0.tick(1.0);
    }
    fn double_click(&mut self, selector: &str) {
        self.0.click(selector);
        self.0.click(selector);
        self.settle();
        self.0.tick(1.0);
    }
    fn key(&mut self, key: NamedKey) {
        self.0.press(Key::Named(key));
        self.settle();
    }
    fn add(&mut self, title: &str) {
        self.click("#new");
        self.0.type_text(title);
        self.key(NamedKey::Enter);
    }
    fn texts(&self, selector: &str) -> Vec<String> {
        let doc = self.0.doc.inner();
        let ids = doc.query_selector_all(selector).unwrap();
        ids.iter()
            .map(|id| doc.get_node(*id).unwrap().text_content())
            .collect()
    }
    fn count(&self, selector: &str) -> usize {
        self.texts(selector).len()
    }
    #[track_caller]
    fn expect(&self, todos: &[&str], done: usize, count: &str) {
        assert_eq!(self.texts("li label"), todos);
        assert_eq!(self.count("li.done"), done);
        assert_eq!(self.texts("#count"), [count]);
    }
}

fn scenario(app: App) {
    let mut ui = Ui::new(app);
    assert_eq!(ui.count("#app.empty"), 1);

    ui.add("Купить молоко");
    ui.expect(&["Купить молоко"], 0, "1 item left");
    ui.add("  <b>walk</b> & talk ");
    ui.add("   ");
    ui.expect(&["Купить молоко", "<b>walk</b> & talk"], 0, "2 items left");
    assert_eq!(ui.count("#app.empty"), 0);

    // Complete one, then filter
    ui.click("li:nth-child(1) .toggle");
    ui.expect(&["Купить молоко", "<b>walk</b> & talk"], 1, "1 item left");
    ui.click("[data-filter=active]");
    ui.expect(&["<b>walk</b> & talk"], 0, "1 item left");
    ui.click("[data-filter=completed]");
    ui.expect(&["Купить молоко"], 1, "1 item left");
    assert_eq!(ui.texts("nav a.selected"), ["Completed"]);
    ui.click("[data-filter=all]");

    // Edit: Enter saves, Escape does not, clicking elsewhere saves, an empty title deletes
    ui.double_click("li:nth-child(2) label");
    assert_eq!(ui.count(".edit"), 1);
    ui.0.type_text("!");
    ui.key(NamedKey::Enter);
    let edited = ui.texts("li:nth-child(2) label").remove(0);
    assert!(edited.contains('!') && edited.contains("walk"), "{edited}");
    ui.double_click("li:nth-child(2) label");
    ui.0.type_text("???");
    ui.key(NamedKey::Escape);
    assert_eq!(
        ui.texts("li:nth-child(2) label"),
        std::slice::from_ref(&edited)
    );
    ui.double_click("li:nth-child(2) label");
    ui.0.type_text("#");
    ui.click("h1");
    assert_eq!(ui.count(".edit"), 0);
    assert!(ui.texts("li:nth-child(2) label")[0].contains('#'));

    // Everything at once
    ui.click("#toggle-all");
    assert_eq!(ui.count("li.done"), 2);
    ui.click("#toggle-all");
    assert_eq!(ui.count("li.done"), 0);
    ui.click("li:nth-child(2) .toggle");
    ui.click("#clear");
    ui.expect(&["Купить молоко"], 0, "1 item left");
    ui.click("li .destroy");
    ui.expect(&[], 0, "0 items left");
    assert_eq!(ui.count("#app.empty"), 1);
}

#[test]
fn rust() {
    scenario(todomvc::rust::app());
}

#[cfg(feature = "js")]
#[test]
fn javascript() {
    scenario(todomvc::js());
}

#[cfg(feature = "js")]
#[test]
fn mixed() {
    scenario(todomvc::mixed::app());
}
