//! React and Preact run the same app and pass the same scenario.

use blitz_test_harness::Harness;
use palmor::{PalmorDocument, Value, json};
use std::time::Duration;

struct Ui(Harness<PalmorDocument>);

impl Ui {
    fn settle(&mut self) {
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(2));
            self.0.tick(0.016);
        }
        assert_eq!(self.0.doc.take_errors(), Vec::<String>::new());
    }
    fn click(&mut self, selector: &str) {
        self.0.click(selector);
        self.settle();
    }
    fn type_into(&mut self, selector: &str, text: &str) {
        self.click(selector);
        self.0.type_text(text);
        self.settle();
    }
    #[track_caller]
    fn expect(&mut self, code: &str, value: Value) {
        assert_eq!(self.0.doc.eval(code).unwrap(), value, "{code}");
    }
}

fn scenario(name: &str) {
    let mut ui = Ui(Harness::wrap(frameworks::app(name).into_document()));
    ui.settle();
    let text = |s: &str| format!("document.querySelector({s:?}).textContent");
    ui.expect(&text("h1"), json!("Tasks"));
    ui.expect(&text("#box"), json!("120x40 "));

    // A controlled input that changes what is typed
    ui.type_into("#title", "ab");
    ui.expect("document.querySelector('#title').value", json!("AB"));
    ui.click("#add");
    ui.expect(
        "[...document.querySelectorAll('li label')].map((l) => l.textContent)",
        json!(["First", "AB"]),
    );
    ui.expect(
        "[document.querySelector('#title').value, document.querySelector('#add').disabled]",
        json!(["", true]),
    );

    // A controlled checkbox, clicked itself and through its label
    ui.click("li:nth-child(1) input");
    ui.expect(&text("#summary"), json!("1 of 2 done"));
    ui.click("li:nth-child(2) label");
    ui.expect(&text("#summary"), json!("2 of 2 done"));
    ui.click("li:nth-child(1) input");
    ui.expect(
        "[...document.querySelectorAll('li input')].map((i) => i.checked)",
        json!([false, true]),
    );
    // One whose state never changes: React checks it again, Preact leaves what the user did.
    // Both do the same in Chromium
    ui.click("#locked");
    ui.expect(
        "document.querySelector('#locked').checked",
        json!(name == "react"),
    );

    ui.type_into("#query", "fir");
    ui.expect("document.querySelectorAll('li').length", json!(1));
    ui.click("li .remove");
    ui.expect(&text("#summary"), json!("1 of 1 done"));

    ui.click("#switch");
    ui.expect(
        "[document.querySelector('#theme').value, document.querySelector('#box').className]",
        json!(["dark", "dark"]),
    );
    let (x, y) = ui.0.center_of("#box");
    ui.0.move_mouse_to(x, y);
    ui.settle();
    ui.expect("document.querySelector('#box').style.opacity", json!("1"));
    ui.click("#rust");
    ui.expect(&text("#sum"), json!("42"));
    ui.0.tick(1.0);
    ui.0.tick(1.0);
    ui.settle();
    ui.expect(
        "Number(document.querySelector('#seconds').textContent) >= 2",
        json!(true),
    );
    ui.click("#unmount-box");
    ui.expect("document.querySelector('#box')", json!(null));
    ui.expect(
        "document.querySelector('#icon path').namespaceURI",
        json!("http://www.w3.org/2000/svg"),
    );
}

#[test]
fn react() {
    scenario("react");
}

#[test]
fn preact() {
    scenario("preact");
}
