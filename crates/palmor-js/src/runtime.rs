//! The QuickJS runtime of one document: script execution, events, timers and frames.

use crate::events::{JsEventHandler, dispatch};
use crate::value::{Args, JsonRef, Reply};
use crate::{natives, value};
use blitz_dom::{BaseDocument, EventDriver, NodeId, local_name};
use blitz_traits::events::{DomEvent, EventState, UiEvent};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{
    CatchResultExt, Context, Ctx, Function, IntoJs, Module, Object, Persistent, Runtime, Value,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};
use url::Url;

const PRELUDE: &str = concat!(
    include_str!("js/prefix.js"),
    include_str!("js/events.js"),
    include_str!("js/nodes.js"),
    include_str!("js/elements.js"),
    include_str!("js/window.js"),
    include_str!("js/list.js"),
    include_str!("js/url_search_params.js"),
    include_str!("js/css.js"),
    "})();\n"
);
pub(crate) const STYLESHEETS_JS: &str = concat!(
    "(function () {\n",
    include_str!("js/stylesheets.js"),
    "\n})();\n"
);
#[cfg(feature = "wasm")]
pub(crate) const WASM_JS: &str = include_str!("js/wasm.js");
#[cfg(feature = "webgl")]
pub(crate) const WEBGL_JS: &str = include_str!("js/webgl.js");
pub(crate) const CANVAS_JS: &str = include_str!("js/canvas.js");
pub(crate) const GEOMETRY_JS: &str = include_str!("js/geometry.js");
const PALMOR_MODULE: &str = "const p = globalThis.__palmor;\nexport const { invoke, listen, once, emit, appWindow, fs, dialog, notify, run, list } = p;\nexport default p;\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Log,
    Warn,
    Error,
    Debug,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCommand {
    Minimize,
    ToggleMaximize,
    Close,
    Drag,
    Decorate(bool),
    Reload,
}

#[derive(Debug)]
pub struct FetchRequest {
    pub url: Url,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Debug)]
pub struct FetchResponse {
    pub status: u16,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The rest of the body comes with [`JsRuntime::part`], until [`Part::End`]
    pub more: bool,
}

/// What arrives for the body of a [`FetchResponse`] or for a socket
#[derive(Debug, PartialEq)]
pub enum Part {
    /// The socket is connected, with this protocol
    Open(String),
    Text(String),
    Bytes(Vec<u8>),
    /// The body is complete
    End,
    Failed(String),
    /// The socket is closed. Nothing comes after it.
    Closed {
        code: u16,
        reason: String,
    },
}

/// What a page does with a socket
#[derive(Debug, PartialEq)]
pub enum SocketCall {
    Text(String),
    Bytes(Vec<u8>),
    Close(Option<u16>, String),
    /// Only ask how much is not sent yet
    Waiting,
}

/// What the embedder provides. Every method has a safe default that denies access.
pub trait Host {
    /// Load the source of a script or module
    fn load_script(&self, url: &Url) -> Result<String, String> {
        Err(format!("no loader for {url}"))
    }
    /// Run a command. `Some` settles the promise at once, `None` means that
    /// [`JsRuntime::settle`] will be called with `call` later.
    fn invoke(&self, call: u32, command: &str, args: Args) -> Option<Result<Reply, String>> {
        let _ = (call, args);
        Some(Err(format!("unknown command {command:?}")))
    }
    fn emit(&self, name: &str, payload: serde_json::Value) {
        let _ = (name, payload);
    }
    /// Start a request and later call [`JsRuntime::settle_fetch`]
    fn fetch(&self, call: u32, request: FetchRequest) -> Result<(), String> {
        let _ = call;
        Err(format!("network access to {} is not allowed", request.url))
    }
    /// The page is done with the body of a fetch, or with a socket
    fn fetch_stop(&self, call: u32) {
        let _ = call;
    }
    /// Open a WebSocket. [`JsRuntime::part`] is called with `id` for everything that happens.
    fn socket_open(&self, id: u32, url: Url, protocols: Vec<String>) -> Result<(), String> {
        let _ = (id, protocols);
        Err(format!("network access to {url} is not allowed"))
    }
    /// Returns the number of bytes that are not sent yet
    fn socket_call(&self, id: u32, call: SocketCall) -> usize {
        let _ = (id, call);
        0
    }
    /// Read a file that the user has chosen
    fn read_file(&self, path: &std::path::Path) -> Result<Vec<u8>, String> {
        Err(format!("reading {} is not allowed", path.display()))
    }
    fn storage_load(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn storage_save(&self, items: Vec<(String, String)>) {
        let _ = items;
    }
    fn log(&self, level: LogLevel, message: &str) {
        let _ = (level, message);
    }
    fn window(&self, command: WindowCommand) {
        let _ = command;
    }
    fn open_external(&self, url: &str) {
        let _ = url;
    }
    /// Whether sounds go to the sound card, and what another thread calls when a sound or film
    /// needs the page. Call [`JsRuntime::media_changed`] then.
    fn media_waker(&self) -> (bool, Box<dyn Fn() + Send + Sync>) {
        (false, Box::new(|| {}))
    }
    /// Called for every DOM event after the JS listeners ran
    fn after_event(
        &self,
        link: &DomLink,
        chain: &[NodeId],
        event: &mut DomEvent,
        state: &mut EventState,
    ) {
        let _ = (link, chain, event, state);
    }
}

/// Lets native code change the page while JavaScript holds references to its nodes
#[derive(Clone)]
pub struct DomLink(pub(crate) Rc<Shared>);

impl DomLink {
    /// Remove a node from the page, and free it unless JavaScript refers to it
    pub fn remove(&self, id: NodeId) {
        self.0.tree_changed();
        let mut doc = self.0.doc.borrow_mut();
        let mut in_use = false;
        natives::walk(&doc, id, |n| {
            in_use |= self.0.wrapped.borrow().contains(&n.id)
        });
        if in_use {
            doc.mutate().remove_node(id);
            self.0.removed.borrow_mut().push(id);
        } else if doc.get_node(id).is_some() {
            doc.mutate().remove_and_drop_node(id);
        }
    }

    /// Nodes were parsed from HTML and inserted
    pub fn inserted(&self, ids: &[NodeId]) {
        self.0.tree_changed();
        self.0.inserted.borrow_mut().extend_from_slice(ids);
    }
}

/// Time as seen by scripts: real, or stopped and advanced by hand in tests
#[derive(Clone)]
pub enum Clock {
    Real(Instant),
    Virtual(Rc<Cell<Duration>>),
}

impl Clock {
    pub fn now(&self) -> Duration {
        match self {
            Clock::Real(origin) => origin.elapsed(),
            Clock::Virtual(now) => now.get(),
        }
    }
}

pub struct RuntimeOptions {
    pub base_url: Url,
    pub clock: Clock,
    /// Upper bound of the JS heap in bytes (0: unlimited)
    pub memory_limit: usize,
}

struct Timer {
    due: Duration,
    seq: u64,
    id: u32,
}

/// State shared between the runtime and the native functions
pub(crate) struct Shared {
    pub doc: Rc<RefCell<BaseDocument>>,
    pub host: Rc<dyn Host>,
    pub base_url: Url,
    pub clock: Clock,
    timers: RefCell<Vec<Timer>>,
    timer_seq: Cell<u64>,
    pub wants_frame: Cell<bool>,
    pub watch_layout: Cell<bool>,
    /// Event types that have (or once had) a JS listener
    pub listened: RefCell<HashSet<String>>,
    /// Nodes that have a JS wrapper and therefore must not be freed
    pub wrapped: RefCell<HashSet<NodeId>>,
    /// Inputs whose value was set before they had an editor: the caret goes to the end
    pub caret_at_end: RefCell<HashSet<NodeId>>,
    /// Changes when nodes are added or removed: live collections compare it
    pub tree_version: Cell<u32>,
    /// Changes when classes change too, for the collections that match a selector
    pub match_version: Cell<u32>,
    pub ready_state: Cell<&'static str>,
    pub current_script: Cell<Option<NodeId>>,
    pub visible: Cell<bool>,
    pub focused: Cell<bool>,
    pub warned: RefCell<HashSet<String>>,
    pub errors: RefCell<Vec<String>>,
    pub entry: RefCell<Option<Entry>>,
    /// Changes made by native code that the prelude has not seen yet
    pub removed: RefCell<Vec<NodeId>>,
    pub inserted: RefCell<Vec<NodeId>>,
    pub canvases: RefCell<crate::canvas::Canvases>,
    /// Set when the page uses `WebAssembly`
    #[cfg(feature = "wasm")]
    pub wasm: RefCell<Option<Rc<palmor_wasm::State>>>,
    /// Set when the page uses WebGL
    #[cfg(feature = "webgl")]
    pub webgl: RefCell<Option<Rc<palmor_webgl::State>>>,
    #[cfg(feature = "media")]
    pub media: RefCell<crate::media::Players>,
}

/// The functions that the prelude exports to Rust
#[derive(Clone)]
pub(crate) struct Entry(Persistent<Object<'static>>);

impl Entry {
    pub fn save<'js>(ctx: &Ctx<'js>, object: Object<'js>) -> Self {
        Entry(Persistent::save(ctx, object))
    }
}

impl Shared {
    pub fn tree_changed(&self) {
        self.tree_version
            .set(self.tree_version.get().wrapping_add(1));
        self.matches_changed();
    }
    pub fn matches_changed(&self) {
        self.match_version
            .set(self.match_version.get().wrapping_add(1));
    }
    pub fn set_timer(&self, id: u32, delay_ms: f64) {
        let seq = self.timer_seq.get();
        self.timer_seq.set(seq + 1);
        let delay = Duration::from_secs_f64((delay_ms / 1000.0).clamp(0.0, 1e9));
        self.timers.borrow_mut().push(Timer {
            due: self.clock.now() + delay,
            seq,
            id,
        });
    }
    pub fn clear_timer(&self, id: u32) {
        self.timers.borrow_mut().retain(|t| t.id != id);
    }
    pub fn report(&self, message: String) {
        self.host.log(LogLevel::Error, &message);
        let mut errors = self.errors.borrow_mut();
        if errors.len() < 256 {
            errors.push(message);
        }
    }
    pub fn entry_fn<'js>(&self, ctx: &Ctx<'js>, name: &str) -> Option<Function<'js>> {
        let entry = self.entry.borrow().clone()?;
        entry.0.restore(ctx).ok()?.get(name).ok()
    }
    /// Report the pending exception through `window.onerror` and the host's log
    pub fn catch<'js, T>(&self, ctx: &Ctx<'js>, result: rquickjs::Result<T>) -> Option<T> {
        match result.catch(ctx) {
            Ok(value) => Some(value),
            Err(error) => {
                let value: rquickjs::Result<Value> = match error {
                    rquickjs::CaughtError::Exception(e) => e.into_js(ctx),
                    rquickjs::CaughtError::Value(v) => Ok(v),
                    rquickjs::CaughtError::Error(e) => e.to_string().into_js(ctx),
                };
                match (self.entry_fn(ctx, "fail"), value) {
                    (Some(fail), Ok(value)) => {
                        let _ = fail.call::<_, ()>(("", value));
                    }
                    _ => self.report("JavaScript failed before the runtime was ready".into()),
                }
                None
            }
        }
    }
    /// Tell the prelude about nodes that native code has removed or inserted
    fn sync(&self, ctx: &Ctx<'_>) {
        if self.removed.borrow().is_empty() && self.inserted.borrow().is_empty() {
            return;
        }
        let ids = |list: &RefCell<Vec<NodeId>>| {
            std::mem::take(&mut *list.borrow_mut())
                .into_iter()
                .map(natives::Id)
                .collect()
        };
        let (removed, inserted): (Vec<_>, Vec<_>) = (ids(&self.removed), ids(&self.inserted));
        if let Some(f) = self.entry_fn(ctx, "nativeChanges") {
            let result = f.call::<_, ()>((removed, inserted));
            self.catch(ctx, result);
        }
    }
    pub fn drain_jobs(&self, ctx: &Ctx<'_>) {
        // Every failing job ends the drain, so continue until the queue is empty
        for _ in 0..1000 {
            if ctx.drain_jobs().is_ok() {
                return;
            }
            self.report("a promise job failed".into());
        }
    }
}

struct ModuleResolver(Rc<Shared>);
struct ModuleLoader(Rc<Shared>);

impl Resolver for ModuleResolver {
    fn resolve<'js>(
        &mut self,
        _: &Ctx<'js>,
        base: &str,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == "palmor" {
            return Ok(name.into());
        }
        let base_url = Url::parse(base).unwrap_or_else(|_| self.0.base_url.clone());
        if !name.starts_with(['.', '/']) && Url::parse(name).is_err() {
            return Err(rquickjs::Error::new_resolving_message(
                base,
                name,
                "bare module names are not supported: use a relative path or bundle your dependencies",
            ));
        }
        match base_url.join(name) {
            Ok(url) => Ok(url.into()),
            Err(e) => Err(rquickjs::Error::new_resolving_message(
                base,
                name,
                e.to_string(),
            )),
        }
    }
}

impl Loader for ModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, Declared>> {
        let source = if name == "palmor" {
            PALMOR_MODULE.to_string()
        } else {
            let url = Url::parse(name)
                .map_err(|e| rquickjs::Error::new_loading_message(name, e.to_string()))?;
            let text = self
                .0
                .host
                .load_script(&url)
                .map_err(|e| rquickjs::Error::new_loading_message(name, e))?;
            if url.path().ends_with(".json") {
                format!("export default {text};")
            } else {
                text
            }
        };
        let module = Module::declare(ctx.clone(), name, source)?;
        module.meta()?.set("url", name)?;
        Ok(module)
    }
}

pub struct JsRuntime {
    shared: Rc<Shared>,
    context: Context,
    runtime: Runtime,
}

impl Drop for JsRuntime {
    fn drop(&mut self) {
        // The saved handle must go before the runtime that owns it
        self.context.with(|_ctx| {
            self.shared.entry.borrow_mut().take();
            #[cfg(feature = "wasm")]
            if let Some(wasm) = self.shared.wasm.borrow_mut().take() {
                wasm.clear(&_ctx);
            }
        });
    }
}

impl JsRuntime {
    pub fn new(
        doc: Rc<RefCell<BaseDocument>>,
        host: Rc<dyn Host>,
        options: RuntimeOptions,
    ) -> Self {
        let runtime = Runtime::new().expect("QuickJS runtime");
        if options.memory_limit > 0 {
            runtime.set_memory_limit(options.memory_limit);
        }
        runtime.set_max_stack_size(1024 * 1024);
        let shared = Rc::new(Shared {
            doc,
            host,
            base_url: options.base_url,
            clock: options.clock,
            timers: RefCell::default(),
            timer_seq: Cell::new(0),
            wants_frame: Cell::new(false),
            watch_layout: Cell::new(false),
            listened: RefCell::default(),
            wrapped: RefCell::default(),
            caret_at_end: RefCell::default(),
            tree_version: Cell::new(0),
            match_version: Cell::new(0),
            ready_state: Cell::new("loading"),
            current_script: Cell::new(None),
            visible: Cell::new(true),
            focused: Cell::new(true),
            warned: RefCell::default(),
            errors: RefCell::default(),
            entry: RefCell::default(),
            removed: RefCell::default(),
            inserted: RefCell::default(),
            canvases: RefCell::default(),
            #[cfg(feature = "wasm")]
            wasm: RefCell::default(),
            #[cfg(feature = "webgl")]
            webgl: RefCell::default(),
            #[cfg(feature = "media")]
            media: RefCell::default(),
        });
        runtime.set_loader(ModuleResolver(shared.clone()), ModuleLoader(shared.clone()));
        let context = Context::full(&runtime).expect("QuickJS context");
        context.with(|ctx| {
            let table = natives::table(&ctx, &shared).expect("register native functions");
            ctx.globals()
                .set("__native", table)
                .expect("register native functions");
            let mut options = rquickjs::context::EvalOptions::default();
            options.filename = Some("palmor:prelude".into());
            if let Err(e) = ctx.eval_with_options::<(), _>(PRELUDE, options).catch(&ctx) {
                panic!("the JS prelude failed: {e}");
            }
        });
        Self {
            shared,
            context,
            runtime,
        }
    }

    /// Run `f` with the context, then microtasks
    fn with<T>(&self, f: impl for<'js> FnOnce(&Ctx<'js>, &Shared) -> T) -> T {
        self.context.with(|ctx| {
            self.shared.sync(&ctx);
            let result = f(&ctx, &self.shared);
            self.shared.drain_jobs(&ctx);
            result
        })
    }

    fn call_entry(&self, name: &str, arg: impl for<'js> IntoJs<'js>) -> bool {
        self.with(|ctx, shared| {
            let Some(f) = shared.entry_fn(ctx, name) else {
                return false;
            };
            let result = f.call::<_, Value>((arg,));
            shared
                .catch(ctx, result)
                .is_some_and(|v| v.as_bool().unwrap_or(false))
        })
    }

    pub fn link(&self) -> DomLink {
        DomLink(self.shared.clone())
    }

    /// Follow a link within the page
    pub fn navigate(&mut self, url: &str) {
        self.call_entry("navigate", url);
    }

    /// Notify `matchMedia` listeners after the window or the color scheme changed
    pub fn check_media(&mut self) {
        self.call_entry("checkMedia", ());
    }

    /// Execute the document's `<script>` elements in order, then fire
    /// `DOMContentLoaded` and `load`
    pub fn run_scripts(&mut self) {
        let scripts: Vec<(NodeId, bool)> = {
            let doc = self.shared.doc.borrow();
            let ids = doc.query_selector_all("script").unwrap_or_default();
            ids.into_iter()
                .filter_map(|id| {
                    let kind = doc
                        .get_node(id)?
                        .attr(local_name!("type"))
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    match kind.as_str() {
                        "" | "text/javascript" | "application/javascript" => Some((id, false)),
                        "module" => Some((id, true)),
                        _ => None,
                    }
                })
                .collect()
        };
        self.call_entry("namedGlobals", ());
        // Modules are deferred: they run after all classic scripts
        for module_pass in [false, true] {
            for &(id, _) in scripts.iter().filter(|s| s.1 == module_pass) {
                self.with(|ctx, shared| run_script(ctx, shared, id));
            }
        }
        self.shared.ready_state.set("interactive");
        self.call_entry("documentEvent", "readystatechange");
        self.call_entry("documentEvent", "DOMContentLoaded");
        self.shared.ready_state.set("complete");
        self.call_entry("documentEvent", "readystatechange");
        self.call_entry("windowEvent", "load");
    }

    /// Evaluate code as a classic script. Errors go to the log.
    pub fn eval(&mut self, code: &str) {
        self.with(|ctx, shared| eval_script(ctx, shared, code, "<eval>"));
    }

    /// Evaluate an expression and return its value as JSON (promises are not awaited)
    pub fn eval_json(&mut self, code: &str) -> Result<serde_json::Value, String> {
        self.with(|ctx, _| {
            let value: Value = ctx.eval(code).catch(ctx).map_err(|e| e.to_string())?;
            value::to_json(ctx, &value, "result", 0)
                .catch(ctx)
                .map_err(|e| e.to_string())
        })
    }

    pub fn handle_ui_event(&mut self, event: UiEvent) {
        self.drive(|driver| driver.handle_ui_event(event));
    }

    pub fn handle_dom_event(&mut self, event: DomEvent) {
        self.drive(|driver| driver.handle_dom_event(event));
    }

    /// Dispatch the events that layout and default actions have queued
    pub fn flush_events(&mut self) -> bool {
        if !self.shared.doc.borrow().has_pending_events() {
            return false;
        }
        self.drive(|driver| driver.flush_pending_events());
        true
    }

    fn drive(
        &self,
        f: impl for<'d, 'js, 's> FnOnce(&mut EventDriver<'d, JsEventHandler<'js, 's>>),
    ) {
        self.with(|ctx, _| {
            let mut doc = self.shared.doc.clone();
            f(&mut EventDriver::new(
                &mut doc,
                JsEventHandler {
                    ctx,
                    shared: &self.shared,
                },
            ));
        });
    }

    pub fn next_timer(&self) -> Option<Duration> {
        self.shared.timers.borrow().iter().map(|t| t.due).min()
    }

    /// Run the timers that are due. Returns whether any ran.
    pub fn run_timers(&mut self) -> bool {
        let now = self.shared.clock.now();
        let mut due: Vec<Timer> = Vec::new();
        self.shared.timers.borrow_mut().retain_mut(|t| {
            let is_due = t.due <= now;
            if is_due {
                due.push(Timer { ..*t });
            }
            !is_due
        });
        due.sort_by_key(|t| (t.due, t.seq));
        for timer in &due {
            self.call_entry("timer", timer.id);
        }
        !due.is_empty()
    }

    pub fn wants_frame(&self) -> bool {
        self.shared.wants_frame.get()
    }

    /// Run `requestAnimationFrame` callbacks and media query listeners
    pub fn run_frame(&mut self) {
        self.shared.wants_frame.set(false);
        self.call_entry("frame", self.shared.clock.now().as_secs_f64() * 1000.0);
    }

    /// Show what the page has drawn. Call after layout, before painting.
    pub fn show_canvases(&mut self) {
        self.show_films();
        #[cfg(feature = "webgl")]
        if self.shared.webgl.borrow().is_some() {
            self.call_entry("webglShow", ());
        }
        if !self.shared.canvases.borrow().is_empty() {
            self.call_entry("canvasFlush", ());
            let mut doc = self.shared.doc.borrow_mut();
            self.shared.canvases.borrow_mut().show(&mut doc);
        }
    }

    /// New pictures of films, and ends
    #[cfg(feature = "media")]
    pub fn media_changed(&mut self) {
        let changed = self.shared.media.borrow().changed();
        for (id, ended) in changed {
            let id = crate::natives::Id(id);
            self.call_entry("mediaChanged", rquickjs::convert::List((id, ended)));
        }
        self.shared.doc.borrow().shell_provider.request_redraw();
    }

    fn show_films(&mut self) {
        let found = self.shared.doc.borrow_mut().take_new_media();
        for id in found {
            self.call_entry("mediaFound", crate::natives::Id(id));
        }
        #[cfg(feature = "media")]
        self.shared
            .media
            .borrow_mut()
            .show(&mut self.shared.doc.borrow_mut());
    }

    /// Deliver resize and intersection observations. Call after layout.
    pub fn after_layout(&mut self) {
        if self.shared.watch_layout.get() || self.shared.listened.borrow().contains("resize") {
            self.call_entry(
                "afterLayout",
                self.shared.clock.now().as_secs_f64() * 1000.0,
            );
        }
    }

    pub fn window_event(&mut self, name: &str) {
        self.with(|ctx, shared| {
            dispatch(
                ctx,
                shared,
                &[],
                name,
                0,
                (false, false, true),
                vec![],
                vec![],
            )
        });
    }

    pub fn set_visible(&mut self, visible: bool) {
        if self.shared.visible.replace(visible) != visible {
            self.call_entry("documentEvent", "visibilitychange");
        }
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.shared.focused.set(focused);
    }

    /// Settle the promise of an [`invoke`](Host::invoke) call
    pub fn settle(&mut self, call: u32, result: Result<Reply, String>) {
        self.with(|ctx, shared| {
            let Some(settle) = shared.entry_fn(ctx, "settle") else {
                return;
            };
            let result = match result {
                Ok(reply) => settle.call::<_, ()>((call, true, reply)),
                Err(message) => settle.call((call, false, message)),
            };
            shared.catch(ctx, result);
        });
    }

    /// Something arrived for a body or a socket
    pub fn part(&mut self, id: u32, part: Part) {
        use rquickjs::convert::List;
        match part {
            Part::Open(protocol) => self.call_entry("part", List((id, "open", protocol))),
            Part::Text(text) => self.call_entry("part", List((id, "data", text))),
            Part::Bytes(bytes) => self.call_entry("part", List((id, "data", Reply::Bytes(bytes)))),
            Part::End => self.call_entry("part", List((id, "end"))),
            Part::Failed(error) => self.call_entry("part", List((id, "error", error))),
            Part::Closed { code, reason } => {
                self.call_entry("part", List((id, "close", code, reason)))
            }
        };
    }

    pub fn settle_fetch(&mut self, call: u32, result: Result<FetchResponse, String>) {
        self.with(|ctx, shared| {
            let Some(settle) = shared.entry_fn(ctx, "settle") else {
                return;
            };
            let result = match result {
                Ok(r) => {
                    let headers: Vec<String> =
                        r.headers.into_iter().flat_map(|(k, v)| [k, v]).collect();
                    let value = rquickjs::convert::List((
                        r.status,
                        r.url,
                        headers,
                        Reply::Bytes(r.body),
                        r.more,
                    ));
                    settle.call::<_, ()>((call, true, value))
                }
                Err(message) => settle.call((call, false, message)),
            };
            shared.catch(ctx, result);
        });
    }

    /// Deliver an event to `listen()` callbacks
    pub fn receive(&mut self, name: &str, payload: &serde_json::Value) {
        self.with(|ctx, shared| {
            if let Some(f) = shared.entry_fn(ctx, "receive") {
                let result = f.call::<_, ()>((name, JsonRef(payload)));
                shared.catch(ctx, result);
            }
        });
    }

    /// Uncaught errors since the last call
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.shared.errors.borrow_mut())
    }

    /// Bytes currently allocated by the JS heap
    pub fn heap_bytes(&self) -> usize {
        self.runtime.memory_usage().malloc_size as usize
    }

    pub fn collect_garbage(&self) {
        self.runtime.run_gc();
        self.with(|_, _| ());
    }
}

pub(crate) fn eval_script(ctx: &Ctx<'_>, shared: &Shared, code: &str, name: &str) {
    let mut options = rquickjs::context::EvalOptions::default();
    options.strict = false;
    options.filename = Some(name.into());
    let result = ctx.eval_with_options::<Value, _>(code, options);
    shared.catch(ctx, result);
}

/// Run one `<script>` element
/// Tell the `<script>` that its file has been run, or why not
fn script_event(ctx: &Ctx<'_>, shared: &Shared, name: &str, id: NodeId) {
    if let Some(f) = shared.entry_fn(ctx, "scriptEvent") {
        shared.catch(ctx, f.call::<_, ()>((name, natives::Id(id))));
        shared.drain_jobs(ctx);
    }
}

pub(crate) fn run_script(ctx: &Ctx<'_>, shared: &Shared, id: NodeId) {
    let (src, text, is_module) = {
        let doc = shared.doc.borrow();
        let Some(node) = doc.get_node(id) else { return };
        let src = node.attr(local_name!("src")).map(str::to_string);
        (
            src,
            node.text_content(),
            node.attr(local_name!("type")) == Some("module"),
        )
    };
    let from_file = src.is_some();
    let (code, name) = match src {
        None => (text, shared.base_url.to_string()),
        Some(src) => {
            let loaded = shared.base_url.join(&src).map_err(|e| e.to_string());
            match loaded.and_then(|url| Ok((shared.host.load_script(&url)?, url.to_string()))) {
                Ok(script) => script,
                Err(e) => {
                    shared.report(format!("cannot load script {src}: {e}"));
                    return script_event(ctx, shared, "error", id);
                }
            }
        }
    };
    if is_module {
        // Inline modules need a name of their own but resolve against the document
        let name = if name == shared.base_url.as_str() {
            format!("{name}#module-{}", id.as_u64())
        } else {
            name
        };
        let promise = Module::declare(ctx.clone(), name.clone(), code).and_then(|module| {
            module.meta()?.set("url", name)?;
            Ok(module.eval()?.1)
        });
        if let Some(promise) = shared.catch(ctx, promise) {
            shared.drain_jobs(ctx);
            if let Some(result) = promise.result::<Value>() {
                shared.catch(ctx, result);
            }
        }
    } else {
        shared.current_script.set(Some(id));
        eval_script(ctx, shared, &code, &name);
        shared.current_script.set(None);
    }
    shared.drain_jobs(ctx);
    if from_file {
        script_event(ctx, shared, "load", id);
    }
}
