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
    // Windows takes both kinds of slashes
    let path = dir.to_str().unwrap().replace('\\', "/");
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

#[test]
fn a_list_keeps_only_the_rows_in_view() {
    let mut p = Page::new(app("<style>body { margin: 0 } #box { height: 200px; overflow: auto } #l > div { height: 20px }</style>
        <div id=box><div id=l></div></div><table><tbody id=t></tbody></table>
        <script type=module>
        import { list } from 'palmor';
        let made = 0;
        const row = (tag) => (i, el) => { el ??= (made++, document.createElement(tag)); el.innerHTML = tag === 'tr' ? `<td>${i}</td><td> x</td>` : `row ${i}`; return el; };
        const texts = (el) => [...el.children].slice(1, -1).map((e) => parseInt(e.textContent.replace('row ', '')));
        const range = (el) => { const t = texts(el); return [t[0], t.at(-1), t.every((x, i) => x === t[0] + i)]; };
        const rows = list(l, { count: 10000, row: row('div') });
        Object.assign(globalThis, { list, rows, row, range, made: () => made });
        </script>"));
    p.tick();
    // Ten rows are in view, and eight more on the side that has more
    assert_eq!(
        p.0.doc.eval("[range(l), box.scrollHeight]").unwrap(),
        json!([[0, 17, true], 200_000])
    );
    p.0.doc.eval("box.scrollTop = 100_010; 0").unwrap();
    p.tick();
    p.tick();
    assert_eq!(
        p.0.doc
            .eval("[range(l), box.scrollHeight, box.scrollTop]")
            .unwrap(),
        json!([[4992, 5018, true], 200_000, 100_010])
    );
    // Rows are used again: no more were created than fit
    let made = p.0.doc.eval("made()").unwrap();
    assert!(made.as_u64().unwrap() <= 27, "{made}");
    // Shorter, to the end, and one row drawn again
    assert_eq!(
        p.0.doc
            .eval("rows.count = 100; rows.scrollTo(99); l.children[3].textContent = 'old'; rows.refresh(); [range(l)[1], range(l)[2], box.scrollHeight, box.scrollTop]")
            .unwrap(),
        json!([99, true, 2000, 1800])
    );
    assert_eq!(
        p.0.doc
            .eval("rows.count = 0; const none = l.children.length; rows.destroy(); [none, l.children.length]")
            .unwrap(),
        json!([2, 0])
    );
    // In a table that scrolls with the window
    let table = p.0.doc
        .eval("list(t, { count: 5000, row: row('tr') }); const h = t.children[1].children[0].getBoundingClientRect().height; [range(t)[0], range(t)[2], t.children.length < 100, h > 0]")
        .unwrap();
    assert_eq!(table, json!([0, true, true, true]));
    p.0.doc.eval("window.scrollTo(0, 50_000); 0").unwrap();
    p.tick();
    p.tick();
    let first = p.0.doc.eval("range(t)").unwrap();
    assert!(
        first[0].as_u64().unwrap() > 1000 && first[2] == true,
        "{first}"
    );
}

#[test]
fn the_document_receives_the_scroll_event_of_the_page() {
    let mut p = Page::new(app("<div style='height: 5000px'></div><script>
        const log = [];
        addEventListener('scroll', (e) => log.push(['window', e.target === document]));
        document.addEventListener('scroll', (e) => log.push(['document', e.bubbles]));
        document.documentElement.addEventListener('scroll', () => log.push('html'));
        </script>"));
    p.0.doc.eval("window.scrollTo(0, 300); 0").unwrap();
    p.tick();
    p.tick();
    assert_eq!(
        p.0.doc.eval("log").unwrap(),
        json!([["document", true], ["window", true]])
    );
}

#[test]
fn a_list_made_in_rust_keeps_only_the_rows_in_view() {
    let list = std::rc::Rc::new(std::cell::RefCell::new(None));
    let (made, used) = (list.clone(), list.clone());
    let app = app("<style>body { margin: 0 } #box { height: 200px; overflow: auto } td { padding: 0; height: 20px }</style>
        <button id=b></button><div id=box><table style='border-spacing: 0'><tbody id=t></tbody></table></div>
        <script>const range = () => { const r = [...t.children].slice(1, -1).map((e) => parseInt(e.textContent)); return [r[0], r.at(-1), r.every((x, i) => x === r[0] + i)]; }</script>")
        .ready(move |cx| {
            let row = |i| format!("<tr><td>{i}</td><td> x</td></tr>");
            *made.borrow_mut() = Some(cx.query("#t").list(10_000, row));
        })
        .on("#b", "click", move |_| used.borrow().as_ref().unwrap().set_count(100));
    let mut p = Page::new(app);
    p.tick();
    let state = "[range(), box.scrollHeight, Math.round(box.scrollTop)]";
    assert_eq!(
        p.0.doc.eval(state).unwrap(),
        json!([[0, 17, true], 200_000, 0])
    );
    p.0.doc.eval("box.scrollTop = 100_010; 0").unwrap();
    p.tick();
    assert_eq!(
        p.0.doc.eval(state).unwrap(),
        json!([[4992, 5018, true], 200_000, 100_010])
    );
    list.borrow().as_ref().unwrap().scroll_to(7000);
    p.tick();
    assert_eq!(
        p.0.doc.eval(state).unwrap(),
        json!([[6992, 7017, true], 200_000, 140_000])
    );
    p.0.click("#b");
    p.tick();
    p.tick();
    assert_eq!(
        p.0.doc.eval(state).unwrap(),
        json!([[82, 99, true], 2000, 1800])
    );
}

#[test]
fn reads_its_own_files_without_permission() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/assets");
    let assets = palmor::Assets::folder(dir);
    let mut page = Page::new(App::new("files").assets(assets).html("<p>"));
    let code = "(await fetch('words.json').then((r) => r.json())).hello";
    assert_eq!(page.result(code), json!([true, "привет"]));
    assert_eq!(page.result("(await fetch('no.json')).ok")[0], false);
}

#[cfg(feature = "media")]
#[test]
fn plays_a_film() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../palmor-media/tests/data");
    let html = "<div id=box></div><script>window.log = []</script>";
    let mut page = Page::new(
        App::new("film")
            .assets(palmor::Assets::folder(dir))
            .html(html),
    );
    // Elements from a template play too
    let code = "new Promise((done) => { box.innerHTML = '<video id=v autoplay muted src=film.mp4></video>'; const v = box.firstChild; for (const e of ['loadedmetadata', 'play', 'playing', 'pause', 'ended', 'error']) v.addEventListener(e, () => { log.push(e); if (e === 'ended' || e === 'error') done([log, v.videoWidth, v.duration.toFixed(1), v.paused, v.offsetWidth]); }); v.playbackRate = 8; })";
    assert_eq!(
        page.result(code)[1],
        json!([
            ["loadedmetadata", "play", "playing", "pause", "ended"],
            96,
            "2.0",
            true,
            96
        ])
    );
    let code = "new Promise((done) => { const a = new Audio('hevc.mp4'); a.play().catch((e) => done([e.name, a.error.code])); })";
    assert_eq!(page.result(code)[1], json!(["NotSupportedError", 4]));
}
