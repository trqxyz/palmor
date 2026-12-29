//! Calls and events between JavaScript and Rust.

use blitz_test_harness::Harness;
use palmor::{App, AppHandle, Bytes, PalmorDocument, Permissions, State, Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[palmor::command]
fn add(a: i64, b: i64) -> i64 {
    a + b
}
#[palmor::command]
fn greet(user_name: String, title: Option<String>) -> Result<String, String> {
    if user_name.is_empty() {
        return Err("the name is empty".into());
    }
    Ok(format!("{}{user_name}", title.unwrap_or_default()))
}
#[palmor::command]
fn invert(data: Bytes, by: u8) -> Bytes {
    Bytes(data.0.iter().map(|x| x ^ by).collect())
}
#[palmor::command]
async fn later(ms: u64) -> &'static str {
    std::thread::sleep(Duration::from_millis(ms));
    "done"
}
#[palmor::command]
fn broken() {
    panic!("on purpose")
}
#[palmor::command(inline)]
fn push(list: State<Mutex<Vec<i32>>>, item: i32) -> usize {
    let mut list = list.lock().unwrap();
    list.push(item);
    list.len()
}
#[palmor::command]
fn steps(app: AppHandle) {
    for i in 0..3 {
        app.emit("step", i);
    }
    app.run(|cx| {
        cx.query("#out").set_text("from a worker");
    });
}

fn app(html: &str) -> App {
    App::new("dev.palmor.test")
        .html(html)
        .manage(Mutex::new(Vec::<i32>::new()))
        .commands(palmor::commands![
            add, greet, invert, later, broken, push, steps
        ])
}

struct Page(Harness<PalmorDocument>);

impl Page {
    fn new(app: App) -> Self {
        let mut page = Page(Harness::wrap(app.into_document()));
        page.0.pump();
        page
    }
    fn tick(&mut self) {
        std::thread::sleep(Duration::from_millis(1));
        self.0.tick(0.016);
    }
    /// The value of a promise: `[true, value]` or `[false, "Name: message"]`
    #[track_caller]
    fn result(&mut self, code: &str) -> Value {
        let code = format!(
            "globalThis.r = null; (async () => ({code}))().then((v) => r = [true, v], (e) => r = [false, `${{e.name}}: ${{e.message}}`]); 0"
        );
        self.0.doc.eval(&code).unwrap();
        for _ in 0..500 {
            let value = self.0.doc.eval("r").unwrap();
            if !value.is_null() {
                return value;
            }
            self.tick();
        }
        panic!("the promise did not settle: {code}")
    }
}

#[test]
fn arguments_and_results() {
    let mut p = Page::new(app(
        "<script type=module>import * as palmor from 'palmor'; Object.assign(globalThis, palmor)</script>",
    ));
    assert_eq!(
        p.result("await invoke('add', { a: 2, b: -5 })"),
        json!([true, -3])
    );
    // snake_case in Rust is camelCase in JavaScript, both are accepted
    assert_eq!(
        p.result("await invoke('greet', { userName: 'Аня', title: 'г-жа ' })"),
        json!([true, "г-жа Аня"])
    );
    assert_eq!(
        p.result("await invoke('greet', { user_name: 'x' })"),
        json!([true, "x"])
    );
    assert_eq!(
        p.result("await invoke('invert', { data: new Uint8Array([0, 1, 255]), by: 255 }).then((b) => [b.constructor.name, ...new Uint8Array(b)])"),
        json!([true, ["ArrayBuffer", 255, 254, 0]])
    );
    assert_eq!(
        p.result("await invoke('push', { item: 7 })"),
        json!([true, 1])
    );
    assert_eq!(
        p.result("await invoke('push', { item: 8 })"),
        json!([true, 2])
    );
}

#[test]
fn errors_name_the_problem() {
    let mut p = Page::new(app(
        "<script type=module>import * as palmor from 'palmor'; Object.assign(globalThis, palmor)</script>",
    ));
    for (code, message) in [
        (
            "invoke('add', { a: 1 })",
            "command \"add\": missing argument \"b\"",
        ),
        (
            "invoke('add', { a: 1, b: 'x' })",
            "command \"add\": argument \"b\": invalid type: string \"x\", expected i64",
        ),
        (
            "invoke('greet', { userName: '' })",
            "command \"greet\": the name is empty",
        ),
        (
            "invoke('invert', { data: [1], by: 1 })",
            "command \"invert\": argument \"data\" must be an ArrayBuffer or a Uint8Array",
        ),
        (
            "invoke('broken')",
            "command \"broken\": command \"broken\" panicked: on purpose",
        ),
    ] {
        assert_eq!(
            p.result(&format!("await {code}")),
            json!([false, format!("CommandError: {message}")])
        );
    }
    let unknown = p.result("await invoke('nope')");
    assert!(
        unknown[1]
            .as_str()
            .unwrap()
            .contains("unknown command \"nope\". Registered with App::commands: [add,"),
        "{unknown}"
    );
}

#[test]
fn long_commands_do_not_block_the_page() {
    let mut p = Page::new(app(
        "<button id=b>x</button><script>let clicks = 0; b.onclick = () => clicks++; __palmor.invoke('later', { ms: 300 }).then((v) => globalThis.answer = v)</script>",
    ));
    let start = Instant::now();
    p.0.click("#b");
    p.tick();
    assert!(start.elapsed() < Duration::from_millis(150));
    assert_eq!(
        p.0.doc.eval("[clicks, globalThis.answer ?? null]").unwrap(),
        json!([1, null])
    );
    while start.elapsed() < Duration::from_millis(600) {
        p.tick();
    }
    assert_eq!(p.0.doc.eval("answer").unwrap(), "done");
}

#[test]
fn events_go_both_ways() {
    let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = got.clone();
    let app = app("<p id=out></p><script>const log = []; __palmor.listen('step', (n) => log.push(n)); __palmor.emit('hello', { from: 'js' })</script>")
        .listen("hello", move |cx, payload| {
            sink.borrow_mut().push(payload);
            cx.emit("step", "reply");
        });
    let mut p = Page::new(app);
    p.tick();
    assert_eq!(*got.borrow(), [json!({ "from": "js" })]);
    p.result("await __palmor.invoke('steps')");
    p.tick();
    assert_eq!(
        p.0.doc.eval("[log, out.textContent]").unwrap(),
        json!([["reply", 0, 1, 2], "from a worker"])
    );
}

#[test]
fn files_programs_and_network_need_permission() {
    let dir = std::env::temp_dir().join(format!("palmor-app-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "привет").unwrap();
    let path = dir.to_str().unwrap();
    let html = "<script type=module>import * as palmor from 'palmor'; Object.assign(globalThis, palmor)</script>";

    let mut closed = Page::new(app(html));
    for code in [
        &format!("fs.readText('{path}/a.txt')"),
        &format!("fs.write('{path}/b.txt', 'x')"),
        "run('true')",
        "fetch('https://example.com/')",
    ] {
        let result = closed.result(&format!("await {code}"));
        assert!(
            result[1].as_str().unwrap().contains("is not allowed"),
            "{code}: {result}"
        );
    }
    assert!(!dir.join("b.txt").exists());

    let permissions = Permissions::none().read(&dir).write(&dir).run("echo");
    let mut open = Page::new(app(html).permissions(permissions));
    assert_eq!(
        open.result(&format!("await fs.readText('{path}/a.txt')")),
        json!([true, "привет"])
    );
    assert_eq!(
        open.result(&format!("await fs.write('{path}/b.txt', 'x')")),
        json!([true, null])
    );
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "x");
    assert_eq!(
        open.result("(await run('echo', ['a b'])).stdout"),
        json!([true, "a b\n"])
    );
    assert_eq!(
        open.result("await run('rm').catch((e) => e.message.includes('is not allowed'))"),
        json!([true, true])
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rust_and_javascript_share_the_page() {
    let app = app("<ul id=l><li>1</li></ul><button id=b>x</button><script>const first = l.firstElementChild; b.onclick = () => l.append('js')</script>")
        .on("#b", "click", |cx| {
            cx.query("#l li").remove();
            cx.query("#l").append_html("<li onclick='globalThis.hit = 1'>rust</li>");
        });
    let mut p = Page::new(app);
    p.0.pump();
    p.0.click("#b");
    // The node removed by Rust stays usable for the script that holds it
    assert_eq!(
        p.0.doc
            .eval("[l.textContent, first.textContent, first.isConnected]")
            .unwrap(),
        json!(["jsrust", "1", false])
    );
    p.0.click("#l li");
    assert_eq!(p.0.doc.eval("hit").unwrap(), 1);
}
