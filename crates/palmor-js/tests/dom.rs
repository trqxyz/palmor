//! DOM behaviour tests. Expected values follow the DOM, HTML and CSSOM standards.

use blitz_dom::{BaseDocument, DocumentConfig};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::shell::{ColorScheme, Viewport};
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
    fn advance(&mut self, ms: u64) {
        self.now.set(self.now.get() + Duration::from_millis(ms));
        self.js.run_timers();
    }
    fn frame(&mut self) {
        self.js.run_frame();
        self.doc.borrow_mut().resolve_at_frame_time();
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
