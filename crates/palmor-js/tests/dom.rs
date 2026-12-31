//! DOM behaviour tests. Expected values follow the DOM, HTML and CSSOM standards.

use blitz_dom::{BaseDocument, DocumentConfig};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::net::DataUriNetProvider;
use blitz_traits::shell::{ColorScheme, Viewport};
use blitz_traits::time::Timestamp;
use palmor_js::{
    Args, Clock, FetchRequest, FetchResponse, Host, JsRuntime, LogLevel, Reply, RuntimeOptions,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use url::Url;

#[derive(Default)]
struct TestHost {
    log: RefCell<Vec<String>>,
    emitted: RefCell<Vec<(String, serde_json::Value)>>,
    pending: RefCell<Vec<u32>>,
    saved: RefCell<Vec<(String, String)>>,
}

impl Host for TestHost {
    fn load_script(&self, url: &Url) -> Result<String, String> {
        match url.path() {
            "/math.js" => Ok(
                "export const twice = (x) => x * 2; export const here = import.meta.url;".into(),
            ),
            "/lib.js" => Ok("window.lib = 7".into()),
            path => Err(format!("{path} not found")),
        }
    }
    fn invoke(&self, call: u32, command: &str, args: Args) -> Option<Result<Reply, String>> {
        match command {
            "echo" => Some(Ok(Reply::Json(args.data.into()))),
            "bytes" => Some(Ok(Reply::Bytes(
                args.blobs[0].1.iter().rev().copied().collect(),
            ))),
            "later" => {
                self.pending.borrow_mut().push(call);
                None
            }
            _ => Some(Err(format!("unknown command {command:?}"))),
        }
    }
    fn emit(&self, name: &str, payload: serde_json::Value) {
        self.emitted.borrow_mut().push((name.into(), payload));
    }
    fn fetch(&self, call: u32, request: FetchRequest) -> Result<(), String> {
        if request.url.host_str() != Some("allowed.test") {
            return Err(format!("network access to {} is not allowed", request.url));
        }
        self.pending.borrow_mut().push(call);
        Ok(())
    }
    fn storage_save(&self, items: Vec<(String, String)>) {
        *self.saved.borrow_mut() = items;
    }
    fn log(&self, level: LogLevel, message: &str) {
        self.log.borrow_mut().push(format!("{level:?} {message}"));
    }
}

struct Page {
    js: JsRuntime,
    doc: Rc<RefCell<BaseDocument>>,
    host: Rc<TestHost>,
    now: Rc<Cell<Duration>>,
}

fn page(html: &str) -> Page {
    let config = DocumentConfig {
        viewport: Some(Viewport::new(800, 600, 1.0, ColorScheme::Light)),
        base_url: Some("palmor://app/index.html".into()),
        html_parser_provider: Some(Arc::new(HtmlProvider)),
        net_provider: Some(DataUriNetProvider::shared(None)),
        ..Default::default()
    };
    let html = format!("<!DOCTYPE html><style>body {{ margin: 0 }}</style>{html}");
    let doc: BaseDocument = HtmlDocument::from_html(&html, config).into();
    let doc = Rc::new(RefCell::new(doc));
    let host = Rc::new(TestHost::default());
    let now = Rc::new(Cell::new(Duration::ZERO));
    let options = RuntimeOptions {
        base_url: Url::parse("palmor://app/index.html").unwrap(),
        clock: Clock::Virtual(now.clone()),
        memory_limit: 0,
    };
    let mut js = JsRuntime::new(doc.clone(), host.clone(), options);
    js.run_scripts();
    Page { js, doc, host, now }
}

impl Page {
    /// Run code that must not raise anything
    #[track_caller]
    fn run(&mut self, code: &str) {
        self.js.eval(code);
        assert_eq!(self.js.take_errors(), Vec::<String>::new());
    }
    #[track_caller]
    fn eq(&mut self, code: &str, expected: impl Into<serde_json::Value>) {
        match self.js.eval_json(code) {
            Ok(value) => assert_eq!(value, expected.into(), "{code}"),
            Err(e) => panic!("{code}: {e}"),
        }
    }
    /// Take the pictures that have arrived and tell the page
    fn images(&mut self) {
        self.doc.borrow_mut().handle_messages();
        self.js.flush_events();
    }
    fn advance(&mut self, ms: u64) {
        self.now.set(self.now.get() + Duration::from_millis(ms));
        self.js.run_timers();
    }
    /// Click with the mouse
    fn click(&mut self, x: f32, y: f32) {
        use blitz_traits::events::*;
        let event = BlitzPointerEvent {
            id: BlitzPointerId::MOUSE,
            is_primary: true,
            coords: PointerCoords {
                page_x: x,
                page_y: y,
                screen_x: x,
                screen_y: y,
                client_x: x,
                client_y: y,
            },
            button: MouseEventButton::Main,
            buttons: MouseEventButtons::from(MouseEventButton::Main),
            mods: Default::default(),
            details: PointerDetails::default(),
            element: Point::default(),
            active_pointers: Default::default(),
        };
        for data in [
            UiEventData::PointerMove(event.clone()),
            UiEventData::PointerDown(event.clone()),
            UiEventData::PointerUp(event),
        ] {
            self.js.handle_ui_event(UiEvent::untimed(data));
        }
        self.frame();
    }
    fn frame(&mut self) {
        self.js.run_frame();
        self.doc
            .borrow_mut()
            .resolve_frame(Timestamp::from_duration(self.now.get()));
        self.js.flush_events();
        self.js.after_layout();
        assert_eq!(self.js.take_errors(), Vec::<String>::new());
    }
}

macro_rules! json { ($($t:tt)*) => { serde_json::json!($($t)*) } }

#[test]
fn tree() {
    let mut p = page("<ul id=list><li>a</li><!--c--><li class='x y'>b</li></ul>");
    p.eq("list.children.length", 2);
    p.eq("list.childNodes.length", 3);
    p.eq("list.childNodes[1].nodeType", 8);
    p.eq(
        "list.firstChild === list.children[0] && list.lastChild === list.children[1]",
        true,
    );
    p.eq("list.lastElementChild.previousSibling.data", "c");
    p.eq("document.querySelector('.x') === list.children[1]", true);
    p.eq(
        "list instanceof HTMLUListElement && list instanceof HTMLElement && list instanceof Node",
        true,
    );
    p.eq(
        "Object.prototype.toString.call(document.createElement('input'))",
        "[object HTMLInputElement]",
    );
    p.run("const li = document.createElement('li'); li.append('c', document.createElement('b')); list.insertBefore(li, list.firstChild);");
    p.eq(
        "list.innerHTML",
        "<li>c<b></b></li><li>a</li><!--c--><li class=\"x y\">b</li>",
    );
    p.run("list.replaceChildren(...[...list.children].reverse())");
    p.eq("list.textContent", "bac");
    p.run("li.remove()");
    p.eq("li.isConnected || li.parentNode !== null", false);
    p.eq(
        "(() => { try { li.appendChild(li) } catch (e) { return e.name } })()",
        "HierarchyRequestError",
    );
    p.eq(
        "(() => { try { list.removeChild(li) } catch (e) { return e.name } })()",
        "NotFoundError",
    );
    p.eq(
        "(() => { try { list.querySelector('::') } catch (e) { return e.name } })()",
        "SyntaxError",
    );
    p.run("const f = document.createDocumentFragment(); f.append(document.createElement('i'), 'z'); list.appendChild(f)");
    p.eq(
        "[f.childNodes.length, list.lastChild.data]",
        json!([0, "z"]),
    );
    p.eq("list.compareDocumentPosition(list.firstChild) & 16", 16);
    p.run("const t = document.createElement('template'); t.innerHTML = '<p>1</p><p>2</p>';");
    p.eq(
        "[t.content.children.length, t.childNodes.length, t.content.cloneNode(true).textContent]",
        json!([2, 0, "12"]),
    );
    p.eq("t.outerHTML", "<template><p>1</p><p>2</p></template>");
    p.run("list.insertAdjacentHTML('beforeend', '<em>q</em>')");
    p.eq("list.lastChild.outerHTML", "<em>q</em>");
}

#[test]
fn attributes_and_style() {
    let mut p = page("<div id=d class=a data-user-id=7 style='color: red'></div>");
    p.run("d.classList.add('b', 'c'); d.classList.toggle('a'); d.classList.replace('c', 'z')");
    p.eq("d.className", "b z");
    p.eq("d.dataset.userId", "7");
    p.run("d.dataset.fooBar = 1; delete d.dataset.userId");
    p.eq(
        "d.getAttributeNames()",
        json!(["id", "class", "style", "data-foo-bar"]),
    );
    p.run("d.style.marginTop = '4px'; d.style.setProperty('--gap', '3px'); d.style.width = 'nonsense'");
    p.eq(
        "[d.style.color, d.style.marginTop, d.style.getPropertyValue('--gap'), d.style.width]",
        json!(["red", "4px", "3px", ""]),
    );
    p.eq("getComputedStyle(d).marginTop", "4px");
    p.eq(
        "getComputedStyle(d).getPropertyValue('color')",
        "rgb(255, 0, 0)",
    );
    p.run("d.style.cssText = 'width: 50px; height: 20px'; d.hidden = true");
    p.eq(
        "[d.offsetWidth, d.hasAttribute('hidden')]",
        json!([0, true]),
    );
    p.run("d.hidden = false; d.toggleAttribute('open'); d.title = 'T'; d.tabIndex = 3");
    p.eq("[d.offsetWidth, d.getAttribute('title'), d.getAttribute('tabindex'), d.getAttribute('missing')]", json!([50, "T", "3", null]));
    p.eq("'gridTemplateColumns' in d.style && CSS.supports('display', 'grid') && !CSS.supports('display', 'nope')", true);
}

#[test]
fn events() {
    let mut p = page(
        "<div id=outer><button id=b onclick='log.push(\"inline \" + event.type + (this === b))'>x</button></div>",
    );
    p.run(
        "const log = [];
         for (const [n, el] of Object.entries({ window, document, outer, b })) {
             el.addEventListener('click', (e) => log.push('capture ' + n + e.eventPhase), true);
             el.addEventListener('click', (e) => log.push('bubble ' + n + e.eventPhase));
         }
         b.click();",
    );
    p.eq(
        "log",
        json!([
            "capture window1",
            "capture document1",
            "capture outer1",
            "capture b2",
            "inline clicktrue",
            "bubble b2",
            "bubble outer3",
            "bubble document3",
            "bubble window3"
        ]),
    );
    p.run(
        "log.length = 0; const e = document.createElement('p'); let n = 0;
         const obj = { handleEvent(ev) { n += this === obj ? 1 : 100; } };
         e.addEventListener('x', obj); e.addEventListener('x', obj);
         const ac = new AbortController(); e.addEventListener('x', () => n += 10, { signal: ac.signal });
         e.addEventListener('x', () => n += 1000, { once: true });
         e.dispatchEvent(new Event('x')); ac.abort(); e.dispatchEvent(new CustomEvent('x', { detail: 5 }));",
    );
    p.eq("n", 1012);
    p.run("outer.addEventListener('y', (ev) => { ev.preventDefault(); ev.stopPropagation(); }); document.addEventListener('y', () => log.push('no'));");
    p.eq(
        "[b.dispatchEvent(new Event('y', { bubbles: true, cancelable: true })), log.length]",
        json!([false, 0]),
    );
    // An exception in a listener is reported and does not stop the others
    p.js.eval("window.onerror = (m) => { log.push(m); return true; }; e.addEventListener('z', () => { throw new Error('boom') }); e.addEventListener('z', () => log.push('after')); e.dispatchEvent(new Event('z'))");
    p.eq(
        "log.map((x) => String(x).replace('Uncaught ', ''))",
        json!(["Error: boom", "after"]),
    );
}

#[test]
fn checked_before_the_input_is_in_the_page() {
    let mut p = page("<div id=box></div>");
    p.run(
        "const make = (f) => { const i = document.createElement('input'); f(i); return i; };
         const list = [
             make((i) => { i.type = 'checkbox'; i.checked = true; }),
             make((i) => { i.checked = true; i.type = 'checkbox'; }),
             make((i) => { i.type = 'checkbox'; i.setAttribute('checked', ''); i.checked = false; }),
             make((i) => { i.type = 'checkbox'; }),
         ];",
    );
    let expected = json!([true, true, false, false]);
    p.eq("list.map((i) => i.checked)", expected.clone());
    p.run("box.append(...list)");
    p.eq("list.map((i) => i.checked)", expected.clone());
    p.eq("list.map((i) => i.matches(':checked'))", expected);
}

#[test]
fn input_from_the_user() {
    use blitz_traits::events::*;
    let mut p = page(
        "<input id=i value=ab><input type=checkbox id=c style='position:absolute;left:0;top:100px;margin:0;width:20px;height:20px'>",
    );
    p.frame();
    p.run("const log = []; for (const t of ['input', 'change', 'keydown', 'focus', 'click', 'pointerdown', 'mousedown']) addEventListener(t, (e) => log.push([t, e.target.id, e.isTrusted].join(' ')), true); i.focus()");
    p.eq(
        "[document.activeElement === i, log]",
        json!([true, ["focus i true"]]),
    );
    p.run("log.length = 0; i.setSelectionRange(1, 1)");
    let key = |state, text: &str| BlitzKeyEvent {
        key: keyboard_types::Key::Character(text.into()),
        code: keyboard_types::Code::KeyX,
        modifiers: Default::default(),
        location: keyboard_types::Location::Standard,
        is_auto_repeating: false,
        is_composing: false,
        state,
        text: Some(text.into()),
    };
    p.js.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(key(
        KeyState::Pressed,
        "Я",
    ))));
    p.eq(
        "[i.value, i.selectionStart, i.getAttribute('value'), log]",
        json!(["aЯb", 2, "ab", ["keydown i true", "input i true"]]),
    );
    p.run("i.value = 'new'");
    p.eq(
        "[i.value, i.getAttribute('value'), i.defaultValue]",
        json!(["new", "ab", "ab"]),
    );
    p.run("i.addEventListener('keydown', (e) => e.preventDefault())");
    p.js.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(key(
        KeyState::Pressed,
        "q",
    ))));
    p.eq("i.value", "new");
    p.run("log.length = 0; c.click()");
    p.eq(
        "[c.checked, log]",
        json!([true, ["click c false", "input c true", "change c true"]]),
    );
    p.run("c.addEventListener('click', (e) => e.preventDefault()); c.click()");
    p.eq("c.checked", true);
}

#[test]
fn layout_queries() {
    let mut p = page(
        "<div id=s style='width:100px;height:50px;overflow:auto;border:2px solid;position:relative'><div id=k style='height:500px;margin:5px 5px 0'></div></div>",
    );
    p.eq("(({ x, y, width, height, right, bottom }) => [x, y, width, height, right, bottom])(s.getBoundingClientRect())", json!([0, 0, 104, 54, 104, 54]));
    p.eq("[s.offsetWidth, s.clientHeight, s.clientLeft, s.scrollHeight, k.offsetTop, k.offsetParent === s]", json!([104, 50, 2, 505, 5, true]));
    p.run("s.scrollTop = 30");
    p.eq(
        "[s.scrollTop, k.getBoundingClientRect().top]",
        json!([30, -23]),
    );
    p.eq(
        "[innerWidth, innerHeight, devicePixelRatio, document.documentElement.clientWidth]",
        json!([800, 600, 1, 800]),
    );
    p.eq("document.elementFromPoint(10, 10) === k", true);
    p.eq(
        "[matchMedia('(min-width: 700px)').matches, matchMedia('(min-width: 900px)').matches]",
        json!([true, false]),
    );
}

#[test]
fn timers_and_frames() {
    let mut p = page("");
    p.run("const log = []; setTimeout(() => log.push('b'), 20); setTimeout((x) => log.push(x), 10, 'a'); const iv = setInterval(() => { log.push('i'); if (log.length > 4) clearInterval(iv) }, 15); clearTimeout(setTimeout(() => log.push('no'), 1)); Promise.resolve().then(() => log.push('micro')); queueMicrotask(() => log.push('m2'))");
    p.eq("log", json!(["micro", "m2"]));
    assert_eq!(p.js.next_timer(), Some(Duration::from_millis(10)));
    p.advance(20);
    p.eq("log", json!(["micro", "m2", "a", "i", "b"]));
    p.advance(100);
    p.eq("log.length", 6);
    assert_eq!(p.js.next_timer(), None);
    p.run("let at; requestAnimationFrame((t) => { at = t; requestAnimationFrame(() => at = 'second') }); cancelAnimationFrame(requestAnimationFrame(() => at = 'no'))");
    assert!(p.js.wants_frame());
    p.frame();
    p.eq("at", 120);
    p.frame();
    p.eq("at", "second");
    assert!(!p.js.wants_frame());
}

#[test]
fn observers() {
    let mut p = page(
        "<div id=a style='width:100px;height:40px;padding:3px'></div><div style='height:2000px'></div><div id=far style='height:100px'></div>",
    );
    p.run(
        "const log = [];
         new MutationObserver((r) => log.push(r.map((m) => [m.type, m.attributeName, m.oldValue, m.addedNodes.length]))).observe(a, { attributes: true, attributeOldValue: true, childList: true, subtree: true });
         a.id = 'a'; a.appendChild(document.createElement('i')).title = 'x';",
    );
    p.eq(
        "log",
        json!([[
            ["attributes", "id", "a", 0],
            ["childList", null, null, 1],
            ["attributes", "title", null, 0]
        ]]),
    );
    p.run("const sizes = []; const ro = new ResizeObserver((es) => sizes.push(es.map((e) => [e.contentRect.width, e.contentRect.height, e.borderBoxSize[0].inlineSize]))); ro.observe(a)");
    p.frame();
    p.eq("sizes", json!([[[100, 40, 106]]]));
    p.run("a.style.width = '200px'");
    p.frame();
    p.eq("sizes[1]", json!([[200, 40, 206]]));
    p.run("const seen = []; new IntersectionObserver((es) => es.forEach((e) => seen.push([e.target.id, e.isIntersecting, e.intersectionRatio])), { threshold: 0.5 }).observe(far)");
    p.frame();
    p.eq("seen", json!([["far", false, 0]]));
    p.run("scrollTo(0, 1600)");
    p.frame();
    p.eq("seen", json!([["far", false, 0], ["far", true, 1]]));
}

#[test]
fn custom_elements() {
    let mut p = page("<x-tag label=one></x-tag>");
    p.run(
        "const log = [];
         class XTag extends HTMLElement {
             static observedAttributes = ['label'];
             constructor() { super(); log.push('new'); }
             connectedCallback() { log.push('connected'); }
             disconnectedCallback() { log.push('disconnected'); }
             attributeChangedCallback(n, a, b) { log.push([n, a, b]); }
         }
         customElements.define('x-tag', XTag);
         const x = document.querySelector('x-tag'); x.setAttribute('label', 'two'); x.remove();",
    );
    p.eq(
        "[x instanceof XTag, log]",
        json!([
            true,
            [
                "new",
                ["label", null, "one"],
                "connected",
                ["label", "one", "two"],
                "disconnected"
            ]
        ]),
    );
}

#[test]
fn web_apis() {
    let mut p = page("");
    p.eq("(() => { const u = new URL('../b?x=1#h', 'https://e.com:8080/a/c/d'); u.searchParams.append('y', 'z w'); return [u.href, u.host, u.pathname, u.searchParams.get('x')] })()", json!(["https://e.com:8080/a/b?x=1&y=z+w#h", "e.com:8080", "/a/b", "1"]));
    p.eq("[new TextDecoder().decode(new TextEncoder().encode('Привет 👋')), btoa('hi'), atob('aGk=')]", json!(["Привет 👋", "aGk=", "hi"]));
    p.eq("(() => { const a = { d: new Date(5), m: new Map([[1, { z: 1 }]]) }; a.self = a; const b = structuredClone(a); return [b !== a, b.self === b, b.d.getTime(), b.m.get(1).z] })()", json!([true, true, 5, 1]));
    p.run(
        "localStorage.setItem('k', 1); localStorage.other = 'v'; sessionStorage.setItem('s', 's')",
    );
    p.eq(
        "[localStorage.k, localStorage.length, localStorage.getItem('none')]",
        json!(["1", 2, null]),
    );
    assert_eq!(p.host.saved.borrow().len(), 2);
    p.eq(
        "[location.pathname, crypto.randomUUID().length, document.readyState]",
        json!(["/index.html", 36, "complete"]),
    );
    p.run("const log = []; addEventListener('popstate', (e) => log.push(e.state)); history.pushState({ a: 1 }, '', '/two'); history.pushState(null, '', '?q'); history.back()");
    p.eq("location.href", "palmor://app/two?q");
    p.advance(1);
    p.eq(
        "[location.href, log]",
        json!(["palmor://app/two", [{ "a": 1 }]]),
    );
    p.run("console.log('n=%d', 5, { a: [1, 'x'] })");
    assert_eq!(
        p.host.log.borrow().last().unwrap(),
        "Log n=5 {a: [1, \"x\"]}"
    );
    p.eq(
        "new DOMMatrix('translate(5px, 6px) scale(2)').toString()",
        "matrix(2, 0, 0, 2, 5, 6)",
    );
}

#[test]
fn stylesheets() {
    let mut p = page("<div id=d></div><style id=st>#d { color: red }</style>");
    p.eq("[document.styleSheets.length, st.sheet.cssRules.length, st.sheet.cssRules[0].selectorText]", json!([2, 1, "#d"]));
    p.run("st.sheet.insertRule('#d { width: 33px }', 1)");
    p.eq(
        "[d.offsetWidth, st.sheet.cssRules[1].style.width]",
        json!([33, "33px"]),
    );
    p.run("const s = document.createElement('style'); s.textContent = '#d { width: 44px }'; document.head.appendChild(s)");
    p.eq("d.offsetWidth", 44);
}

#[test]
fn scripts() {
    let mut p = page(
        "<script>window.order = ['classic ' + document.currentScript.tagName + document.readyState]; document.addEventListener('DOMContentLoaded', () => order.push('dcl'));</script>
         <script type=module>import { twice, here } from './math.js'; import { invoke } from 'palmor'; order.push('module ' + twice(21) + here + typeof invoke);</script>
         <script>order.push('second'); window.onload = () => order.push('load');</script>
         <script type='text/plain'>order.push('never')</script>",
    );
    p.eq(
        "order",
        json!([
            "classic SCRIPTloading",
            "second",
            "module 42palmor://app/math.jsfunction",
            "dcl",
            "load"
        ]),
    );
    p.run("const s = document.createElement('script'); s.textContent = 'order.push(\"dynamic\")'; document.body.appendChild(s); document.body.insertAdjacentHTML('beforeend', '<script>order.push(\"no\")</' + 'script>')");
    p.eq("order.at(-1)", "dynamic");
    let mut broken = page(
        "<script>let a = ;</script><script>nope()</script><script type=module>import 'lodash'</script>",
    );
    let errors = broken.js.take_errors();
    assert_eq!(errors.len(), 3, "{errors:#?}");
    assert!(
        errors[0].contains("SyntaxError")
            && errors[1].contains("nope")
            && errors[2].contains("bare module"),
        "{errors:#?}"
    );
}

#[test]
fn commands() {
    let mut p = page("");
    p.run("const log = []; const ok = (v) => log.push(v), no = (e) => log.push([e.name, e.message, e.command]); __palmor.invoke('echo', { a: [1, 2.5, 'x', null, { b: true }], big: 5000000000 }).then(ok, no); __palmor.invoke('nope').then(ok, no); __palmor.invoke('bytes', { data: new Uint8Array([1, 2, 3]) }).then((b) => log.push([b instanceof ArrayBuffer, ...new Uint8Array(b)])); __palmor.invoke('echo', { f() {} }).then(ok, no)");
    p.eq(
        "log",
        json!([
            { "a": [1, 2.5, "x", null, { "b": true }], "big": 5000000000i64 },
            ["CommandError", "unknown command \"nope\"", "nope"],
            [true, 3, 2, 1],
            ["CommandError", "f: functions and symbols cannot be sent to Rust", "echo"]
        ]),
    );
    p.run("log.length = 0; __palmor.invoke('later').then(ok, no); __palmor.listen('tick', ok); __palmor.emit('hello', { n: 1 })");
    let call = p.host.pending.borrow_mut().pop().unwrap();
    p.js.settle(call, Ok(Reply::Json(json!("done"))));
    p.js.receive("tick", &json!([1]));
    p.eq("log", json!(["done", [1]]));
    assert_eq!(
        p.host.emitted.borrow()[0],
        ("hello".to_string(), json!({ "n": 1 }))
    );
}

#[test]
fn fetch() {
    let mut p = page("");
    p.run("const log = []; fetch('https://denied.test/').catch((e) => log.push(e.name + ': ' + e.message)); fetch('https://allowed.test/x', { method: 'post', body: 'hi' }).then(async (r) => log.push([r.status, r.ok, r.headers.get('X-A'), await r.json()]))");
    let call = p.host.pending.borrow_mut().pop().unwrap();
    let response = FetchResponse {
        status: 201,
        url: "https://allowed.test/x".into(),
        headers: vec![("x-a".into(), "1".into())],
        body: b"[1]".to_vec(),
        more: false,
    };
    p.js.settle_fetch(call, Ok(response));
    p.eq(
        "log",
        json!([
            "TypeError: Failed to fetch: network access to https://denied.test/ is not allowed",
            [201, true, "1", [1]]
        ]),
    );
}

#[test]
fn removed_nodes_are_freed() {
    let mut p = page("<div id=box></div>");
    let count = |p: &Page| p.doc.borrow().tree().len();
    p.js.collect_garbage();
    let before = count(&p);
    p.run("for (let i = 0; i < 500; i++) { const e = document.createElement('div'); e.innerHTML = '<b>x</b>'; box.appendChild(e); } box.textContent = ''; for (let i = 0; i < 500; i++) document.createElement('p')");
    p.run("window.kept = document.createElement('section'); kept.innerHTML = '<i>1</i>'");
    p.js.collect_garbage();
    p.js.collect_garbage();
    p.eq("kept.firstChild.textContent", "1");
    let after = count(&p);
    assert!(after <= before + 10, "{before} nodes before, {after} after");
}

#[test]
fn checkbox_state_is_visible_to_click_listeners() {
    let mut p = page("<label id=l>x<input type=checkbox id=c></label>");
    p.run("const log = []; c.addEventListener('click', () => log.push(c.checked)); l.click()");
    p.eq("[c.checked, log]", json!([true, [true]]));
}

#[test]
fn collections_are_live() {
    let mut p =
        page("<ul id=l><li class=a>1</li>text<li>2</li></ul><table><tbody id=b></tbody></table>");
    let got = p.js.eval_json(
        r#"
        const kids = l.children, all = l.childNodes, a = document.getElementsByClassName("a"), li = l.getElementsByTagName("li");
        const before = [kids.length, all.length, a.length, li.length];
        l.append(document.createElement("li"));
        l.lastChild.className = "a";
        const after = [kids.length, all.length, a.length, li.length];
        l.firstChild.remove();
        b.innerHTML = "<tr><td>1</td></tr>".repeat(5000);
        for (let i = 0; i < b.rows.length; i++) b.rows[i].cells[0].textContent = i;
        [before, after, kids[0].textContent, kids[9] === undefined, kids === l.children, Array.isArray(kids),
         kids instanceof HTMLCollection, [...all].length, Array.from(kids, (e) => e.localName), Object.keys(kids),
         "0" in kids, "5" in kids, b.rows[4999].textContent, all.item(0).data]
        "#,
    );
    assert_eq!(
        got.unwrap(),
        serde_json::json!([
            [2, 3, 1, 2],
            [3, 4, 2, 3],
            "2",
            true,
            true,
            false,
            true,
            3,
            ["li", "li"],
            ["0", "1"],
            true,
            false,
            "4999",
            "text"
        ])
    );
}

#[test]
fn modal_dialogs_and_popovers() {
    use blitz_traits::events::*;
    use keyboard_types::{Code, Key, NamedKey};
    let mut p = page(
        "<button id=out style='position:absolute;left:0;top:0;width:50px;height:20px'></button>
        <dialog id=d><form method=dialog><input id=a><button id=ok value=yes>OK</button></form></dialog>
        <div id=pop popover style='margin:0;padding:0;border:0;width:50px;height:20px'></div>",
    );
    p.frame();
    let press = |p: &mut Page, named: NamedKey| {
        let event = BlitzKeyEvent {
            key: Key::Named(named),
            code: Code::Unidentified,
            modifiers: Default::default(),
            location: keyboard_types::Location::Standard,
            is_auto_repeating: false,
            is_composing: false,
            state: KeyState::Pressed,
            text: None,
        };
        p.js.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(event)));
        p.frame();
    };
    p.run("const log = []; for (const t of ['cancel', 'close']) d.addEventListener(t, () => log.push(t)); out.focus(); d.showModal()");
    p.frame();
    p.eq(
        "[d.open, d.matches(':modal'), document.activeElement.id, document.elementFromPoint(5, 5).id]",
        json!([true, true, "a", "d"]),
    );
    // Tab stays in the dialog
    press(&mut p, NamedKey::Tab);
    p.eq("document.activeElement.id", "ok");
    press(&mut p, NamedKey::Tab);
    p.eq("document.activeElement.id", "a");

    press(&mut p, NamedKey::Escape);
    p.eq(
        "[d.open, d.matches(':modal'), document.activeElement.id, document.elementFromPoint(5, 5).id, log]",
        json!([false, false, "out", "out", ["cancel", "close"]]),
    );
    p.run("d.addEventListener('cancel', (e) => e.preventDefault(), { once: true }); d.showModal()");
    p.frame();
    press(&mut p, NamedKey::Escape);
    p.eq("d.open", true);
    p.run("ok.click()");
    p.frame();
    p.eq("[d.open, d.returnValue]", json!([false, "yes"]));

    p.run("pop.addEventListener('toggle', (e) => log.push(e.newState)); log.length = 0; pop.showPopover()");
    p.frame();
    p.eq("document.elementFromPoint(5, 5).id", "pop");
    p.run("pop.togglePopover()");
    p.frame();
    p.eq(
        "[document.elementFromPoint(5, 5).id, log]",
        json!(["out", ["open", "closed"]]),
    );
}

#[test]
fn popovers_close_by_themselves() {
    use blitz_traits::events::*;
    use keyboard_types::{Code, Key, NamedKey};
    let mut p = page(
        "<style>body{margin:0} button{position:absolute;top:0;width:50px;height:20px;padding:0} [popover]{margin:0;padding:0;border:0;width:100px;height:100px}</style>
        <button id=b popovertarget=menu style='left:0'></button>
        <button id=c popovertarget=other style='left:60px'></button>
        <div id=menu popover style='left:0;top:100px'><button id=s popovertarget=sub></button></div>
        <div id=sub popover style='left:200px;top:100px'></div>
        <div id=other popover style='left:400px;top:100px'></div>
        <div id=hand popover=manual style='left:600px;top:100px'></div>
        <details id=x name=g><summary>x</summary></details><details id=y name=g open><summary>y</summary></details>",
    );
    p.frame();
    p.run("const log = [], open = () => ['menu', 'sub', 'other', 'hand'].filter((id) => window[id].matches(':popover-open')).join(); for (const t of ['beforetoggle', 'toggle']) for (const e of [menu, sub, other, hand, x, y]) e.addEventListener(t, (e) => log.push(`${e.target.id} ${t} ${e.newState}`)); const take = () => log.splice(0).join(', ')");
    p.click(10.0, 10.0);
    p.eq("open()", "menu");
    p.eq("take()", "menu beforetoggle open, menu toggle open");
    // One opened from inside of it is above it, a click next to that one closes only that one
    p.click(10.0, 110.0);
    p.eq("open()", "menu,sub");
    p.click(50.0, 150.0);
    p.eq("open()", "menu");
    // The own button closes it, the button of another one replaces it
    p.click(10.0, 10.0);
    p.eq("open()", "");
    p.click(10.0, 10.0);
    p.run("take()");
    p.click(70.0, 10.0);
    p.eq("open()", "other");
    p.eq(
        "take()",
        "menu beforetoggle closed, menu toggle closed, other beforetoggle open, other toggle open",
    );
    // A manual one stays until a script closes it
    p.run("hand.showPopover()");
    p.eq("open()", "other,hand");
    p.click(300.0, 400.0);
    p.eq("open()", "hand");
    p.run("hand.hidePopover(); menu.showPopover(); s.click()");
    p.eq("open()", "menu,sub");
    for left in ["menu", ""] {
        let event = BlitzKeyEvent {
            key: Key::Named(NamedKey::Escape),
            code: Code::Escape,
            modifiers: Default::default(),
            location: keyboard_types::Location::Standard,
            is_auto_repeating: false,
            is_composing: false,
            state: KeyState::Pressed,
            text: None,
        };
        p.js.handle_ui_event(UiEvent::untimed(UiEventData::KeyDown(event)));
        p.eq("open()", left);
    }
    // A listener can keep one from opening
    p.run("menu.addEventListener('beforetoggle', (e) => e.preventDefault(), { once: true }); menu.showPopover()");
    p.eq("open()", "");
    // Of the details with one name only one is open
    p.run("take(); x.open = true");
    p.frame();
    p.eq("[x.open, y.open]", json!([true, false]));
    p.eq("take()", "x toggle open, y toggle closed");
}

#[test]
fn created_elements_are_html() {
    let mut p = page("<table><tbody id=body></tbody></table>");
    p.run("const tr = document.createElement('tr'), td = document.createElement('td'); td.textContent = 'x'; tr.append(td); body.append(tr)");
    p.frame();
    p.eq(
        "[tr, td].map((e) => [e.namespaceURI, e.constructor.name, getComputedStyle(e).display])",
        json!([
            [
                "http://www.w3.org/1999/xhtml",
                "HTMLTableRowElement",
                "table-row"
            ],
            [
                "http://www.w3.org/1999/xhtml",
                "HTMLTableCellElement",
                "table-cell"
            ]
        ]),
    );
    p.eq("body.innerHTML", "<tr><td>x</td></tr>");
}

#[test]
fn text_content_replaces_children() {
    let mut p = page("<p id=a>one</p><p id=b>x<b>y</b></p><p id=c></p>");
    p.run("const held = a.firstChild; a.textContent = 'two'");
    p.eq(
        "[held.data, held.parentNode, a.firstChild.data, a.firstChild === held]",
        json!(["one", null, "two", false]),
    );
    p.run("b.textContent = 'z'; c.textContent = ''; c.textContent = 'new'");
    p.eq(
        "[b.innerHTML, b.childNodes.length, c.innerHTML]",
        json!(["z", 1, "new"]),
    );
    p.run("c.textContent = ''");
    p.eq("c.childNodes.length", 0);
    p.run("const seen = []; const o = new MutationObserver((r) => seen.push(...r)); o.observe(c, { childList: true }); c.textContent = 'w'");
    p.eq(
        "seen.concat(o.takeRecords()).map((r) => r.addedNodes[0].data)",
        json!(["w"]),
    );
}

#[test]
fn wrappers_live_as_long_as_their_tree() {
    let mut p = page("<div id=box></div>");
    p.run("{ const a = document.createElement('p'), b = document.createElement('b'); b.mark = 1; a.append(b); window.a = a; }");
    p.js.collect_garbage();
    p.eq("a.firstChild.mark", 1);
    p.run("box.append(a); a = null");
    p.js.collect_garbage();
    p.eq("box.firstChild.firstChild.mark", 1);
    p.run("window.a = box.firstChild; a.remove()");
    p.js.collect_garbage();
    p.eq("a.firstChild.mark", 1);
    p.run("const outer = document.createElement('div'); outer.append(a); a = null");
    p.js.collect_garbage();
    p.eq("outer.firstChild.firstChild.mark", 1);
}

#[test]
fn a_node_cannot_be_put_into_itself() {
    let mut p = page("");
    p.run("const x = document.createElement('div'), y = document.createElement('div'); x.append(y); const tried = [x, y].map((into) => { try { into.append(x); return 'ok'; } catch (e) { return e.name; } })");
    p.eq(
        "tried",
        json!(["HierarchyRequestError", "HierarchyRequestError"]),
    );
}

#[test]
fn collections_follow_classes() {
    let mut p = page("<p class=a id=x></p><p id=y></p>");
    p.run("const found = document.getElementsByClassName('a'), counts = [found.length]; y.classList.add('a'); counts.push(found.length); x.removeAttribute('class'); counts.push(found.length); y.className = ''; counts.push(found.length)");
    p.eq("counts", json!([1, 2, 1, 0]));
}

const CANVAS: &str = "<canvas id=c width=40 height=30></canvas>";
/// `at(x, y)`: the colour of a pixel
const AT: &str = "const x = c.getContext('2d'); const at = (a, b) => [...x.getImageData(a, b, 1, 1).data]; const thrown = (f) => { try { f(); return 'ok'; } catch (e) { return e.name; } }";

#[test]
fn canvas_draws_and_reads_pixels() {
    let mut p = page(CANVAS);
    p.run(AT);
    p.eq("[c.width, c.height, c.offsetWidth, c.getContext('2d') === x, x.canvas === c, x instanceof CanvasRenderingContext2D, c.getContext('webgl')]", json!([40, 30, 40, true, true, true, null]));
    p.run("x.fillStyle = 'red'; x.fillRect(0, 0, 10, 10); x.translate(20, 0); x.fillStyle = 'rgb(0 0 255 / 50%)'; x.fillRect(0, 0, 5, 5)");
    p.eq("at(5, 5)", json!([255, 0, 0, 255]));
    p.eq("at(22, 2)", json!([0, 0, 255, 128]));
    p.eq("at(12, 2)", json!([0, 0, 0, 0]));
    // A path keeps the transform with which it was made
    p.run("x.resetTransform(); x.fillStyle = '#0f0'; x.beginPath(); x.translate(10, 10); x.moveTo(0, 0); x.lineTo(10, 0); x.lineTo(10, 10); x.lineTo(0, 10); x.setTransform(1, 0, 0, 1, 0, 0); x.fill()");
    p.eq("at(15, 15)", json!([0, 255, 0, 255]));
    p.eq(
        "[x.isPointInPath(15, 15), x.isPointInPath(5, 5), x.isPointInStroke(15, 10)]",
        json!([true, false, true]),
    );
    p.run("x.save(); x.beginPath(); x.rect(0, 0, 5, 5); x.clip(); x.clearRect(0, 0, 40, 30); x.restore()");
    p.eq(
        "[at(2, 2), at(7, 7)]",
        json!([[0, 0, 0, 0], [255, 0, 0, 255]]),
    );
    // Any new size clears it, also the same one
    p.run("x.lineWidth = 7; c.width = 40");
    p.eq(
        "[at(7, 7), x.lineWidth, x.fillStyle]",
        json!([[0, 0, 0, 0], 1, "#000000"]),
    );
}

#[test]
fn canvas_state_is_checked() {
    let mut p = page(CANVAS);
    p.run(AT);
    p.run("x.fillStyle = 'rgba(1, 2, 3, 0.5)'; x.strokeStyle = 'nonsense'; x.globalAlpha = 2; x.lineWidth = -1; x.lineCap = 'x'; x.globalCompositeOperation = 'x'; x.font = 'x'; x.setLineDash([1, 2, 3])");
    p.eq("[x.fillStyle, x.strokeStyle, x.globalAlpha, x.lineWidth, x.lineCap, x.globalCompositeOperation, x.font, x.getLineDash()]", json!(["rgba(1, 2, 3, 0.5)", "#000000", 1, 1, "butt", "source-over", "10px sans-serif", [1, 2, 3, 1, 2, 3]]));
    p.run("x.save(); x.fillStyle = 'red'; x.font = 'italic bold 20px/2 \"A B\", serif'; x.scale(2, 3)");
    p.eq(
        "[x.fillStyle, x.font, x.getTransform().a, x.getTransform().d]",
        json!(["#ff0000", "italic bold 20px \"A B\", serif", 2, 3]),
    );
    p.run("x.restore()");
    p.eq(
        "[x.fillStyle, x.font, x.getTransform().a]",
        json!(["rgba(1, 2, 3, 0.5)", "10px sans-serif", 1]),
    );
    p.eq("[thrown(() => x.arc(0, 0, -1, 0, 1)), thrown(() => x.getImageData(0, 0, 0, 1)), thrown(() => x.createLinearGradient(0, 0, 1, NaN)), thrown(() => x.drawImage({}, 0, 0)), thrown(() => x.createLinearGradient(0, 0, 1, 1).addColorStop(2, 'red'))]", json!(["IndexSizeError", "IndexSizeError", "TypeError", "TypeError", "IndexSizeError"]));
}

#[test]
fn canvas_gradients_patterns_images_and_paths() {
    let mut p = page(CANVAS);
    p.run(AT);
    p.run("const g = x.createLinearGradient(0, 0, 40, 0); g.addColorStop(0, 'red'); g.addColorStop(0.5, 'red'); g.addColorStop(0.5, 'blue'); x.fillStyle = g; x.fillRect(0, 0, 40, 30)");
    p.eq(
        "[at(5, 5), at(30, 5)]",
        json!([[255, 0, 0, 255], [0, 0, 255, 255]]),
    );
    // A canvas on another, and the change after it
    p.run("const small = new OffscreenCanvas(2, 1), y = small.getContext('2d'); y.fillStyle = '#0f0'; y.fillRect(0, 0, 1, 1); x.clearRect(0, 0, 40, 30); x.drawImage(small, 0, 0); y.fillStyle = 'red'; y.fillRect(0, 0, 1, 1); x.drawImage(small, 10, 0, 20, 10)");
    p.eq(
        "[at(0, 0), at(1, 0), at(12, 5), at(28, 5)]",
        json!([
            [0, 255, 0, 255],
            [0, 0, 0, 0],
            [255, 0, 0, 255],
            [0, 0, 0, 0]
        ]),
    );
    p.run("x.clearRect(0, 0, 40, 30); x.fillStyle = x.createPattern(small, 'repeat'); x.fillRect(0, 0, 40, 30)");
    p.eq(
        "[at(10, 9), at(11, 9)]",
        json!([[255, 0, 0, 255], [0, 0, 0, 0]]),
    );
    p.run("x.clearRect(0, 0, 40, 30); x.fillStyle = 'blue'; const a = new Path2D('M0 0h10v10h-10z'), b = new Path2D(); b.addPath(a, { e: 20 }); b.rect(0, 20, 5, 5); x.fill(b)");
    p.eq(
        "[at(5, 5)[3], at(25, 5)[3], at(2, 22)[3], x.isPointInPath(b, 25, 5)]",
        json!([0, 255, 255, true]),
    );
    p.run("const d = new ImageData(new Uint8ClampedArray([1, 2, 3, 255, 4, 5, 6, 255]), 2); x.putImageData(d, 30, 20)");
    p.eq(
        "[at(30, 20), at(31, 20)]",
        json!([[1, 2, 3, 255], [4, 5, 6, 255]]),
    );
    p.eq(
        "c.toDataURL().slice(0, 30)",
        "data:image/png;base64,iVBORw0K",
    );
}

#[test]
fn canvas_text_has_a_size() {
    let mut p = page(CANVAS);
    p.run(AT);
    p.run("x.font = '20px sans-serif'; const m = x.measureText('Hxg'), wide = x.measureText('HxgHxg'); x.textAlign = 'center'; const middle = x.measureText('Hxg'); x.fillText('HHHH', 20, 20)");
    p.eq("[m.width > 20, Math.abs(wide.width - 2 * m.width) < 2, m.actualBoundingBoxAscent > 10, m.actualBoundingBoxDescent > 2, m.fontBoundingBoxAscent >= m.actualBoundingBoxAscent, middle.actualBoundingBoxLeft > 10]", json!([true, true, true, true, true, true]));
    p.eq(
        "x.getImageData(0, 0, 40, 30).data.some((v) => v > 200)",
        true,
    );
}

#[test]
fn many_canvas_operations_stay_in_order() {
    let mut p = page(CANVAS);
    p.run(AT);
    // More than one list of operations, and two canvases in turn
    p.run("const o = new OffscreenCanvas(40, 30).getContext('2d'); for (let i = 0; i < 5000; i++) { x.fillStyle = `rgb(${i % 256}, 0, 0)`; x.fillRect(0, 0, 40, 30); if (i % 1000 === 0) o.fillRect(i / 1000, 0, 1, 1); }");
    p.eq(
        "[at(3, 3), o.getImageData(0, 0, 6, 1).data.filter((v) => v === 255).length]",
        json!([[4999 % 256, 0, 0, 255], 5]),
    );
}

#[test]
fn images_outside_of_the_document_load() {
    let mut p = page("<div id=d></div>");
    p.run("const url = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg=='; const seen = []; const load = (name, src) => { const i = new Image(); i.onload = () => seen.push(name + ' ' + i.width + i.complete); i.onerror = () => seen.push(name + ' failed'); i.src = src; return i; }; const a = load('a', url); load('b', 'data:image/png;base64,AAAA'); const c = load('c', url); document.getElementById('d').append(c)");
    p.images();
    p.eq("seen.sort()", json!(["a 1true", "b failed", "c 1true"]));
    // Inserting it does not load it again, a new address does
    p.run("seen.length = 0; document.getElementById('d').append(a)");
    p.images();
    p.eq("seen", json!([]));
    p.run("a.remove(); a.src = 'data:image/png;base64,BBBB'");
    p.images();
    p.eq("seen", json!(["a failed"]));
}

#[cfg(feature = "wasm")]
#[test]
fn web_assembly_works_both_ways() {
    let code = wat::parse_str(
        r#"(module
            (import "page" "log" (func $log (param i32 f64)))
            (import "page" "make" (func $make (result externref)))
            (memory (export "memory") 1 3)
            (table (export "table") 2 funcref)
            (global (export "count") (mut i32) (i32.const 5))
            (func $add (export "add") (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1)))
            (func (export "big") (param i64) (result i64) (i64.mul (local.get 0) (i64.const 2)))
            (func (export "say") (call $log (i32.const -1) (f64.const 1.5)))
            (func (export "write") (i32.store8 (i32.const 3) (i32.const 77)))
            (func (export "more") (result i32) (memory.grow (i32.const 1)))
            (func (export "same") (param externref) (result externref) (local.get 0))
            (func (export "made") (result externref) (call $make))
            (func (export "stop") (unreachable))
            (func (export "two") (result i32 f64) (i32.const 1) (f64.const 2))
            (elem (i32.const 0) $add))"#,
    )
    .unwrap();
    let mut p = page("");
    p.run(&format!("const code = new Uint8Array({code:?}); const log = [], thing = {{ a: 1 }}; let e; const page = {{ log: (...a) => log.push(a), make: () => thing }}; const m = new WebAssembly.Module(code); e = new WebAssembly.Instance(m, {{ page }}).exports; const thrown = (f) => {{ try {{ f(); return 'ok'; }} catch (e) {{ return e.name + ': ' + e.message; }} }};"));
    p.eq("[e.add(2, 3), e.add(2 ** 31 - 1, 1), e.add('4', { valueOf: () => 1.9 }), String(e.big(-4n)), e.two()]", json!([5, -2147483648i64, 5, "-8", [1, 2]]));
    p.eq("[e.say(), log]", json!([null, [[-1, 1.5]]]));
    // Shared memory, and a buffer that ends when it grows
    p.run("const old = e.memory.buffer; new Uint8Array(old)[4] = 5; e.write()");
    p.eq(
        "[...new Uint8Array(e.memory.buffer, 2, 3), e.memory.buffer === old, e.more(), old.byteLength, e.memory.buffer.byteLength, new Uint8Array(e.memory.buffer)[3], e.memory.grow(1), e.more()]",
        json!([0, 77, 5, true, 1, 0, 131072, 77, 2, -1]),
    );
    p.eq("[e.same(thing) === thing, e.same(null), e.same(undefined) === undefined, e.made() === thing]", json!([true, null, true, true]));
    p.eq("[e.table.get(0) === e.add, e.table.get(1), e.table.length, e.count.value, (e.count.value = 7, e.count.value)]", json!([true, null, 2, 5, 7]));
    p.eq("[thrown(e.stop), thrown(() => new WebAssembly.Module(new Uint8Array(4))).slice(0, 13), thrown(() => new WebAssembly.Instance(m, { page: {} })).slice(0, 10), thrown(() => e.big(1)), WebAssembly.validate(code)]", json!(["RuntimeError: wasm `unreachable` instruction executed", "CompileError:", "LinkError:", "TypeError: a BigInt is needed", true]));
    // What the page throws goes through, and the page can call back
    p.run("page.log = () => { throw new RangeError('mine'); }; const f = new WebAssembly.Instance(m, { page }).exports; page.log = (a) => log.push(e.add(a, 10)); const h = new WebAssembly.Instance(m, { page }).exports; h.say()");
    p.eq(
        "[thrown(f.say), log.at(-1), f.add(1, 1)]",
        json!(["RangeError: mine", 9, 2]),
    );
    // Many values of the page do not pile up
    p.run("for (let i = 0; i < 20000; i++) e.same({ i })");
}

/// The expected values come from Node 22 with the full ICU library
#[test]
fn formats_for_languages() {
    let mut p = page("");
    p.eq(
        "[(1234567.891).toLocaleString('en-US'), (1234.5).toLocaleString('de'), (1234.5).toLocaleString('es'), (0.256).toLocaleString('fr', { style: 'percent' }), (1.005).toLocaleString('en', { maximumFractionDigits: 2 }), 12345678901234567890n.toLocaleString('en')]",
        json!(["1,234,567.891", "1.234,5", "1234,5", "26\u{a0}%", "1.01", "12,345,678,901,234,567,890"]),
    );
    p.eq(
        "[[-1234.5, 'en-US', 'USD'], [5, 'ru', 'UAH'], [-5, 'nl', 'EUR'], [1500, 'ja', 'JPY']].map(([v, l, currency]) => v.toLocaleString(l, { style: 'currency', currency }))",
        json!(["-$1,234.50", "5,00\u{a0}₴", "€\u{a0}-5,00", "￥1,500"]),
    );
    p.eq(
        "[999, 1234, 999999, 25e6].map((v) => new Intl.NumberFormat('en', { notation: 'compact' }).format(v))",
        json!(["999", "1.2K", "1M", "25M"]),
    );
    p.run("const d = new Date(Date.UTC(2026, 11, 31, 15, 4, 5)), f = (l, o) => new Intl.DateTimeFormat(l, { timeZone: 'UTC', ...o }).format(d)");
    p.eq(
        "[f('en-US'), f('en-US', { dateStyle: 'full', timeStyle: 'short' }), f('ru', { dateStyle: 'long' }), f('ru', { month: 'long' }), f('de', { dateStyle: 'short' }), f('en-GB', { weekday: 'short', day: '2-digit', month: 'short' }), f('ja', { dateStyle: 'medium' })]",
        json!(["12/31/2026", "Thursday, December 31, 2026 at 3:04 PM", "31 декабря 2026 г.", "декабрь", "31.12.26", "Thu 31 Dec", "2026/12/31"]),
    );
    p.eq(
        "[new Intl.RelativeTimeFormat('en', { numeric: 'auto' }).format(-1, 'day'), new Intl.RelativeTimeFormat('ru').format(-3, 'hours'), new Intl.ListFormat('en').format(['a', 'b', 'c']), new Intl.PluralRules('uk').select(22), ['b', 'á', 'a', 'B', 'z10', 'z9'].sort(new Intl.Collator('en', { numeric: true }).compare).join(), [...new Intl.Segmenter().segment('a👨‍👩‍👧é')].length]",
        json!(["yesterday", "3 часа назад", "a, b, and c", "few", "a,á,b,B,z9,z10", 3]),
    );
    p.eq(
        "[typeof Intl.DateTimeFormat().resolvedOptions().timeZone, Intl.NumberFormat('de-AT').resolvedOptions().locale, new Date(NaN).toLocaleString()]",
        json!(["string", "de-AT", "Invalid Date"]),
    );
}

#[test]
fn cookies_live_until_the_end() {
    let mut p = page("");
    p.run("document.cookie = 'a=1; path=/'; document.cookie = 'b=x=y; max-age=100'; document.cookie = 'c=3'; document.cookie = 'c=; expires=Thu, 01 Jan 1970 00:00:00 GMT'; document.cookie = 'a=2'");
    p.eq("document.cookie", json!("a=2; b=x=y"));
}

#[test]
fn xml_http_request() {
    let mut p = page("");
    p.run("const log = [], x = new XMLHttpRequest(); x.open('POST', 'https://allowed.test/x'); x.setRequestHeader('X-B', 'b'); x.responseType = 'json'; x.onreadystatechange = () => log.push(x.readyState); x.onload = () => log.push([x.status, x.response.a, x.getResponseHeader('x-a')]); x.onloadend = () => log.push('end'); const form = new FormData(); form.append('name', 'Ada'); form.append('file', new File(['hi'], 'a.txt', { type: 'text/plain' })); x.send(form)");
    let call = p.host.pending.borrow_mut().pop().unwrap();
    let response = FetchResponse {
        status: 200,
        url: "https://allowed.test/x".into(),
        headers: vec![("x-a".into(), "1".into())],
        body: b"{\"a\":5}".to_vec(),
        more: false,
    };
    p.js.settle_fetch(call, Ok(response));
    p.eq("log", json!([2, 3, 4, [200, 5, "1"], "end"]));
    p.run("log.length = 0; const y = new XMLHttpRequest(); y.open('GET', 'https://denied.test/'); y.onerror = () => log.push('error', y.status); y.send()");
    p.eq("log", json!(["error", 0]));
}

#[test]
fn animates_from_scripts() {
    let mut p = page("<div id=box style='width: 100px; height: 10px'></div>");
    p.frame();
    p.run("const log = [], a = box.animate([{ opacity: 0, backgroundColor: 'red' }, { opacity: 1, backgroundColor: 'red' }], { duration: 1000, easing: 'linear' }); a.onfinish = () => log.push('finish'); a.finished.then((x) => log.push(x === a))");
    p.frame();
    p.advance(500);
    p.frame();
    p.eq(
        "[Math.round(getComputedStyle(box).opacity * 10), Math.round(a.currentTime), a.playState, box.getAnimations().length, document.getAnimations()[0] === a]",
        json!([5, 500, "running", 1, true]),
    );
    p.advance(600);
    p.frame();
    p.eq("[getComputedStyle(box).opacity, a.playState, log.sort().join(), box.getAnimations().length, box.getAttribute('style'), document.querySelectorAll('head style').length]", json!(["1", "finished", "finish,true", 0, "width: 100px; height: 10px;", 1]));
    // The end stays with `forwards`, pause holds, cancel takes everything away
    p.run(
        "const b = box.animate({ width: ['100px', '200px'] }, { duration: 100, fill: 'forwards' })",
    );
    p.advance(150);
    p.frame();
    p.eq("box.offsetWidth", 200);
    p.run("b.cancel(); const c = box.animate({ width: '300px' }, 1000); c.pause(); c.currentTime = 500");
    p.frame();
    p.advance(5000);
    p.frame();
    p.eq("[box.offsetWidth, c.playState]", json!([200, "paused"]));
    p.run("c.cancel()");
    p.frame();
    p.eq("[box.offsetWidth, c.playState]", json!([100, "idle"]));
    // A start time starts an animation, also in the future. This is how Motion does it.
    p.run("log.length = 0; const d = new Animation(new KeyframeEffect(box, { width: ['100px', '300px'] }, { duration: 100, fill: 'both', easing: 'linear' })); d.onfinish = () => log.push('end'); d.startTime = performance.now() + 100");
    p.frame();
    p.advance(50);
    p.frame();
    p.eq(
        "[box.offsetWidth, d.playState, Math.round(d.currentTime)]",
        json!([100, "running", -50]),
    );
    p.advance(100);
    p.frame();
    p.eq(
        "[box.offsetWidth, Math.round(performance.now() - d.startTime)]",
        json!([200, 50]),
    );
    p.advance(100);
    p.frame();
    p.eq(
        "[box.offsetWidth, d.playState, log.join()]",
        json!([300, "finished", "end"]),
    );
}

#[test]
fn scripts_say_when_they_are_ready() {
    let mut p = page("<div style='height: 10px'></div>");
    p.js.eval("const log = []; for (const src of ['/lib.js', '/missing.js']) { const s = document.createElement('script'); s.onload = () => log.push('load', window.lib); s.onerror = () => log.push('error'); s.src = src; document.body.append(s); }");
    assert_eq!(p.js.take_errors().len(), 1);
    p.eq("log", json!(["load", 7, "error"]));
    p.eq("document.documentElement.scrollHeight", 600);
}

#[test]
fn svg_shapes_have_boxes() {
    let mut p = page(
        "<svg style='position:absolute; left:10px; top:20px; width:200px; height:100px' viewBox='0 0 100 50'><g id=g transform='translate(10 0)'><rect id=r x=10 y=5 width=20 height=10 /></g></svg>",
    );
    p.run(
        "const box = (r) => [r.x, r.y, r.width, r.height]; const r = document.querySelector('#r');",
    );
    p.eq("box(r.getBBox())", json!([10, 5, 20, 10]));
    p.eq("box(r.getBoundingClientRect())", json!([50, 30, 40, 20]));
    p.eq("box(g.getBBox())", json!([10, 5, 20, 10]));
    p.eq("const m = r.getCTM(); [m.a, m.e, m.f]", json!([2, 20, 0]));
    p.eq("r.getScreenCTM().e", 30);
}

/// A page with a WebGL context, or nothing on a machine without OpenGL ES
#[cfg(feature = "webgl")]
fn webgl_page(kind: &str) -> Option<Page> {
    let mut p = page("<canvas id=c width=8 height=8></canvas>");
    p.run(&format!("const canvas = document.getElementById('c'); const gl = canvas.getContext('{kind}', {{ antialias: false }}); const at = (x, y) => {{ const b = new Uint8Array(4); gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, b); return [...b]; }}; const make = (v, f) => {{ const p = gl.createProgram(); for (const [t, s] of [[gl.VERTEX_SHADER, v], [gl.FRAGMENT_SHADER, f]]) {{ const h = gl.createShader(t); gl.shaderSource(h, s); gl.compileShader(h); gl.attachShader(p, h); }} gl.linkProgram(p); return p; }};"));
    if p.js.eval_json("gl === null").unwrap() == json!(true) {
        eprintln!("skipped: no OpenGL ES here");
        return None;
    }
    Some(p)
}

#[cfg(feature = "webgl")]
#[test]
fn webgl_draws() {
    let Some(mut p) = webgl_page("webgl") else {
        return;
    };
    p.eq("[canvas.getContext('webgl') === gl, canvas.getContext('2d'), gl instanceof WebGLRenderingContext, gl.drawingBufferWidth, gl.TRIANGLES, WebGLRenderingContext.RGBA]", json!([true, null, true, 8, 4, 6408]));
    p.run("gl.clearColor(0, 0, 1, 1); gl.clear(gl.COLOR_BUFFER_BIT)");
    p.eq("[at(0, 0), gl.getError()]", json!([[0, 0, 255, 255], 0]));
    p.run("const program = make('attribute vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }', 'precision mediump float; uniform vec4 c[2]; void main() { gl_FragColor = c[1]; }'); gl.useProgram(program); const buffer = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buffer); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 0, -1, -1, 1, 0, 1]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0); gl.uniform4fv(gl.getUniformLocation(program, 'c'), [0, 0, 0, 0, 1, 0, 0, 1]); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)");
    p.eq("[at(1, 1), at(6, 1), gl.getError(), [...gl.getUniform(program, gl.getUniformLocation(program, 'c[1]'))], gl.getUniformLocation(program, 'no')]", json!([[255, 0, 0, 255], [0, 0, 255, 255], 0, [1, 0, 0, 1], null]));
    // The state that a page can ask for
    p.eq("[gl.getParameter(gl.ARRAY_BUFFER_BINDING) === buffer, gl.getParameter(gl.CURRENT_PROGRAM) === program, [...gl.getParameter(gl.VIEWPORT)], gl.getParameter(gl.BLEND), gl.getParameter(gl.FRAMEBUFFER_BINDING), gl.isBuffer(buffer)]", json!([true, true, [0, 0, 8, 8], false, null, true]));
    // The picture for others
    p.run("const flat = document.createElement('canvas').getContext('2d'); flat.drawImage(canvas, 0, 0)");
    p.eq("[[...flat.getImageData(1, 4, 1, 1).data], [...flat.getImageData(6, 4, 1, 1).data], canvas.toDataURL().length > 50]", json!([[255, 0, 0, 255], [0, 0, 255, 255], true]));
    // A new size empties the canvas
    p.run("canvas.width = 4");
    p.eq(
        "[at(1, 1), gl.drawingBufferWidth, gl.getError()]",
        json!([[0, 0, 0, 0], 4, 0]),
    );
}

#[cfg(feature = "webgl")]
#[test]
fn webgl_does_not_read_missing_memory() {
    let Some(mut p) = webgl_page("webgl2") else {
        return;
    };
    p.run("gl.useProgram(make('attribute vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }', 'void main() { gl_FragColor = vec4(1.); }')); gl.enableVertexAttribArray(0)");
    // An attribute without a buffer, offsets that would be addresses, no indices
    p.eq("[(gl.drawArrays(gl.TRIANGLES, 0, 3), gl.getError()), (gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 4096), gl.getError()), (gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 0), gl.getError())]", json!([1282, 1282, 1282]));
    // Too little data for a texture, for the pixels and for a buffer
    p.run("gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, 8, gl.STATIC_DRAW)");
    p.eq("[(gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 64, 64, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(16)), gl.getError()), (gl.readPixels(0, 0, 8, 8, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(8)), gl.getError()), (gl.bufferSubData(gl.ARRAY_BUFFER, 4, new Uint8Array(8)), gl.getError())]", json!([1282, 1282, 1281]));
    // Objects of another context, and deleted ones
    p.run("const other = document.createElement('canvas').getContext('webgl2'); const gone = gl.createBuffer(); gl.deleteBuffer(gone)");
    p.eq("[(gl.bindBuffer(gl.ARRAY_BUFFER, other.createBuffer()), gl.getError()), (gl.bindBuffer(gl.ARRAY_BUFFER, gone), gl.getError()), gl.getError()]", json!([1282, 1282, 0]));
    // Two contexts keep to themselves, and many of them do not pile up
    p.run("other.clearColor(0, 1, 0, 1); gl.clearColor(1, 0, 0, 1); other.clear(16384); gl.clear(16384); for (let i = 0; i < 200; i++) document.createElement('canvas').getContext('webgl').clear(16384)");
    p.eq("[at(0, 0), (() => { const b = new Uint8Array(4); other.readPixels(0, 0, 1, 1, 6408, 5121, b); return [...b]; })()]", json!([[255, 0, 0, 255], [0, 255, 0, 255]]));
}

#[cfg(feature = "webgl")]
#[test]
fn webgl_textures_and_buffers() {
    let Some(mut p) = webgl_page("webgl2") else {
        return;
    };
    p.run("const show = make(`#version 300 es\nin vec2 p; out vec2 uv; void main() { uv = p; gl_Position = vec4(p * 2. - 1., 0., 1.); }`, `#version 300 es\nprecision highp float; in vec2 uv; uniform sampler2D t; layout(std140) uniform Tint { vec4 tint; }; out vec4 c; void main() { c = texture(t, uv) * tint; }`); gl.useProgram(show); gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer()); gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW); gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)");
    p.run("const block = gl.createBuffer(); gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, block); gl.bufferData(gl.UNIFORM_BUFFER, new Float32Array([1, 1, 1, 1]), gl.DYNAMIC_DRAW); gl.uniformBlockBinding(show, gl.getUniformBlockIndex(show, 'Tint'), 0)");
    p.run("gl.bindTexture(gl.TEXTURE_2D, gl.createTexture()); for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.NEAREST); const image = new ImageData(new Uint8ClampedArray([255, 0, 0, 255, 0, 0, 255, 255]), 1, 2); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image)");
    p.eq(
        "(gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4), [at(4, 1), at(4, 6), gl.getError()])",
        json!([[255, 0, 0, 255], [0, 0, 255, 255], 0]),
    );
    p.run("gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image); gl.bufferSubData(gl.UNIFORM_BUFFER, 0, new Float32Array([0, 1, 1, 1]))");
    p.eq(
        "(gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4), [at(4, 1), at(4, 6)])",
        json!([[0, 0, 255, 255], [0, 0, 0, 255]]),
    );
    // Draw to a texture, then back
    p.run("const target = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, target); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, null); const f = gl.createFramebuffer(); gl.bindFramebuffer(gl.FRAMEBUFFER, f); gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, target, 0); gl.clearBufferfv(gl.COLOR, 0, [0, 1, 0, 1])");
    p.eq("[gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE, at(1, 1), (gl.bindFramebuffer(gl.FRAMEBUFFER, null), at(4, 1)), gl.getError()]", json!([true, [0, 255, 0, 255], [0, 0, 255, 255], 0]));
    p.run("const back = new Float32Array(2); gl.getBufferSubData(gl.UNIFORM_BUFFER, 4, back); const extension = gl.getExtension('WEBGL_lose_context'); const events = []; for (const k of ['webglcontextlost', 'webglcontextrestored']) canvas.addEventListener(k, () => events.push(k))");
    p.eq("[[...back], gl.isContextLost(), (extension.loseContext(), gl.isContextLost()), gl.getParameter(gl.VERSION), gl.createBuffer(), gl.getError(), gl.getError()]", json!([[1, 1], false, true, null, null, 0x9242, 0]));
    p.run("extension.restoreContext()");
    p.advance(10);
    p.eq(
        "[events, gl.isContextLost(), (gl.clearColor(1, 1, 1, 1), gl.clear(16384), at(0, 0))]",
        json!([
            ["webglcontextlost", "webglcontextrestored"],
            false,
            [255, 255, 255, 255]
        ]),
    );
}

#[test]
fn streams() {
    let mut p = page("");
    p.run("globalThis.log = []; globalThis.all = async (s) => { const out = []; for await (const x of s) out.push(x); return out; }; globalThis.numbers = (n) => { let i = 0; return new ReadableStream({ pull(c) { i < n ? c.enqueue(i++) : c.close(); } }); }");
    p.run("(async () => { log.push(await all(numbers(3))); const [a, b] = numbers(3).tee(); log.push(await all(a), await all(b)); log.push(await all(numbers(4).pipeThrough(new TransformStream({ transform(x, c) { if (x % 2) c.enqueue(x * 10); }, flush(c) { c.enqueue('end'); } })))); })()");
    p.eq(
        "log",
        json!([[0, 1, 2], [0, 1, 2], [0, 1, 2], [10, 30, "end"]]),
    );
    p.run("log.length = 0; (async () => { const s = numbers(9), r = s.getReader(); log.push(s.locked, (await r.read()).value); r.releaseLock(); log.push(s.locked); await numbers(2).pipeTo(new WritableStream({ write(x) { log.push('w' + x); }, close() { log.push('closed'); } })); })()");
    p.eq("log", json!([true, 0, false, "w0", "w1", "closed"]));
    // An error goes both ways
    p.run("log.length = 0; (async () => { const bad = new ReadableStream({ start(c) { c.enqueue(1); c.error(new Error('no')); } }); await all(bad).catch((e) => log.push(e.message)); let gone; const s = new ReadableStream({ pull(c) { c.enqueue(1); }, cancel(e) { gone = e.message; } }); await s.pipeTo(new WritableStream({ write() { throw new Error('full'); } })).catch((e) => log.push(e.message)); log.push(gone); })()");
    p.eq("log", json!(["no", "full", "full"]));
    p.run("log.length = 0; (async () => { log.push(await new Response(numbers(0)).text(), await new Response(new Blob(['ab']).slice(1)).text(), new Response().body, await new Response('é€').body.getReader().read().then((x) => x.value.length)); const d = new TextDecoder(); log.push(d.decode(new Uint8Array([226, 130]), { stream: true }) + d.decode(new Uint8Array([172])), new TextDecoder().decode(new Uint8Array([226, 130]))); })()");
    p.eq("log", json!(["", "b", null, 5, "€", "\u{fffd}"]));
}
