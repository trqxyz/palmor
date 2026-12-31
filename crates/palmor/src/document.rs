//! One loaded page: the Blitz document, its scripts and the Rust handlers.

use crate::core::{Core, Message};
use crate::cx::{CurrentEvent, Cx, Dom};
use crate::net::{self, Net};
#[cfg(not(feature = "js"))]
use blitz_dom::EventDriver;
use blitz_dom::{
    BaseDocument, DocGuard, DocGuardMut, Document, DocumentConfig, EventHandler, LocalName, NodeId,
    local_name,
};
use blitz_html::{HtmlDocument, HtmlProvider};
use blitz_traits::events::{DomEvent, EventState, UiEvent};
use blitz_traits::shell::Viewport;
use blitz_traits::time::Timestamp;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context as TaskContext, Waker};
use std::time::{Duration, Instant};

pub(crate) enum Clock {
    Real(Instant),
    /// Follows the frame times it is given
    #[cfg_attr(not(feature = "testing"), allow(dead_code))]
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

/// A page of the app. Implements Blitz's `Document`, so it can also run without a window.
pub struct PalmorDocument {
    pub(crate) core: Rc<Core>,
    dom: Dom,
    clock: Clock,
    #[cfg(feature = "js")]
    js: palmor_js::JsRuntime,
    #[cfg(feature = "js")]
    seen_viewport: Option<Viewport>,
}

impl PalmorDocument {
    pub(crate) fn load(core: Rc<Core>, size: (u32, u32), clock: Clock) -> Self {
        core.page.set(core.page.get() + 1);
        let base_url = core.base_url();
        let html = match &core.html {
            Some(html) => html.clone(),
            None => net::read_local(core.assets.as_ref(), &base_url)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_else(|e| format!("<h1>palmor</h1><p>{e}</p>")),
        };
        let config = DocumentConfig {
            viewport: Some(Viewport::new(size.0, size.1, 1.0, core.theme.get())),
            base_url: Some(base_url.to_string()),
            net_provider: Some(Arc::new(Net {
                assets: core.assets,
                pool: core.pool.clone(),
                permissions: core.permissions.clone(),
            })),
            navigation_provider: Some(Arc::new(net::Navigation(core.handle.clone()))),
            html_parser_provider: Some(Arc::new(HtmlProvider)),
            scripting: cfg!(feature = "js"),
            defer_file_dialogs: true,
            ..Default::default()
        };
        #[cfg(feature = "js")]
        let html = core.scripts.iter().fold(html, |html, src| {
            let src = crate::Element::escape(src);
            format!("{html}<script type=\"module\" src=\"{src}\"></script>")
        });
        let doc: BaseDocument = HtmlDocument::from_html(&html, config).into();
        let doc = Rc::new(RefCell::new(doc));

        let lists = crate::list::Lists::default();
        #[cfg(feature = "js")]
        let js = {
            let host = crate::host::AppHost {
                core: core.clone(),
                doc: doc.clone(),
                lists: lists.clone(),
                page: core.page.get(),
                #[cfg(feature = "http")]
                network: Default::default(),
            };
            let options = palmor_js::RuntimeOptions {
                base_url,
                clock: match &clock {
                    Clock::Real(origin) => palmor_js::Clock::Real(*origin),
                    Clock::Virtual(now) => palmor_js::Clock::Virtual(now.clone()),
                },
                memory_limit: 0,
            };
            palmor_js::JsRuntime::new(doc.clone(), Rc::new(host), options)
        };
        let dom = Dom {
            doc,
            #[cfg(feature = "js")]
            link: Some(js.link()),
            lists,
        };
        let mut page = Self {
            core,
            dom,
            clock,
            #[cfg(feature = "js")]
            js,
            #[cfg(feature = "js")]
            seen_viewport: None,
        };
        // Rust first: scripts then see the page as `App::ready` left it
        let mut ready = std::mem::take(&mut *page.core.ready.borrow_mut());
        page.with_cx(|cx| ready.iter_mut().for_each(|f| f(cx)));
        page.core.ready.borrow_mut().append(&mut ready);
        #[cfg(feature = "js")]
        page.js.run_scripts();
        page.drain_messages();
        page
    }

    fn with_cx<T>(&self, f: impl FnOnce(&Cx) -> T) -> T {
        f(&Cx {
            core: &self.core,
            dom: &self.dom,
            event: None,
            now: self.clock.now(),
        })
    }

    /// Evaluate JavaScript and return the value as JSON, for tests
    #[cfg(all(feature = "js", feature = "testing"))]
    pub fn eval(&mut self, code: &str) -> Result<serde_json::Value, String> {
        self.js.eval_json(code)
    }

    /// Uncaught JavaScript errors since the last call
    #[cfg(feature = "js")]
    pub fn take_errors(&mut self) -> Vec<String> {
        self.js.take_errors()
    }

    /// Handle what other threads have sent
    pub(crate) fn drain_messages(&mut self) {
        while let Ok(message) = self.core.inbox.try_recv() {
            match message {
                Message::Run(f) => self.with_cx(f),
                Message::Reload => self.core.reload.set(true),
                // The window handles it
                Message::Theme(scheme) => self.core.theme.set(scheme),
                #[cfg(feature = "accessibility")]
                Message::ScreenReader => self.core.screen_reader.set(true),
                Message::Files(page, node, files) => {
                    let mut doc = self.dom.doc.borrow_mut();
                    if page == self.core.page.get() && !files.is_empty() {
                        for file in &files {
                            self.core.permissions.choose(file);
                        }
                        doc.set_files(node, files, Timestamp::from_duration(self.clock.now()));
                    }
                }
                Message::Opened(args) => {
                    self.core.activate.set(true);
                    if let Some(opened) = &self.core.opened {
                        self.with_cx(|cx| opened(cx, args));
                    }
                }
                Message::Navigate(url) => self.navigate(url),
                #[cfg(feature = "js")]
                Message::Emit(name, payload) => self.js.receive(&name, &payload),
                #[cfg(not(feature = "js"))]
                Message::Emit(..) => {}
                #[cfg(feature = "media")]
                Message::Media(page) => {
                    if page == self.core.page.get() {
                        self.js.media_changed();
                    }
                }
                #[cfg(feature = "js")]
                Message::Settle { page, call, result } => {
                    if page == self.core.page.get() {
                        self.js.settle(call, result);
                    }
                }
                #[cfg(feature = "js")]
                Message::Fetched { page, call, result } => {
                    if page == self.core.page.get() {
                        self.js.settle_fetch(call, result);
                    }
                }
                #[cfg(all(feature = "js", feature = "http"))]
                Message::Part { page, id, part } => {
                    if page == self.core.page.get() {
                        self.js.part(id, part);
                    }
                }
            }
        }
    }

    fn navigate(&mut self, url: url::Url) {
        let base = self.core.base_url();
        if url.scheme() == base.scheme() && url.path() == base.path() {
            #[cfg(feature = "js")]
            self.js.navigate(url.as_str());
            #[cfg(not(feature = "js"))]
            {
                self.dom
                    .doc
                    .borrow_mut()
                    .scroll_to_fragment(url.fragment().unwrap_or_default());
            }
        } else {
            net::open_external(&self.core.permissions, &url);
        }
    }

    /// Run timers that are due. Returns when the next one is, on the page's clock.
    pub(crate) fn run_timers(&mut self) -> Option<Duration> {
        let now = self.clock.now();
        let timers = std::mem::take(&mut *self.core.timers.borrow_mut());
        let (due, mut waiting): (Vec<_>, Vec<_>) = timers.into_iter().partition(|t| t.due <= now);
        for mut timer in due {
            self.with_cx(|cx| (timer.run)(cx));
            if let Some(period) = timer.every {
                timer.due = now + period;
                waiting.push(timer);
            }
        }
        // Handlers may have added new ones
        self.core.timers.borrow_mut().append(&mut waiting);
        #[cfg(feature = "js")]
        self.js.run_timers();
        self.next_timer()
    }

    pub(crate) fn next_timer(&self) -> Option<Duration> {
        let next = self.core.timers.borrow().iter().map(|t| t.due).min();
        #[cfg(feature = "js")]
        let next = next.into_iter().chain(self.js.next_timer()).min();
        next
    }

    pub(crate) fn clock_origin(&self) -> Option<Instant> {
        match self.clock {
            Clock::Real(origin) => Some(origin),
            Clock::Virtual(_) => None,
        }
    }

    #[cfg(feature = "js")]
    pub(crate) fn set_visible(&mut self, visible: bool) {
        self.js.set_visible(visible);
    }

    #[cfg(feature = "js")]
    pub(crate) fn set_focused(&mut self, focused: bool) {
        self.js.set_focused(focused);
    }

    /// Create the rows of lists that have come into view
    fn update_lists(&self) {
        let lists = self.dom.lists.borrow().clone();
        if !lists.is_empty() {
            let gone: Vec<_> = lists.iter().filter(|l| !l.update()).collect();
            let mut lists = self.dom.lists.borrow_mut();
            lists.retain(|l| !gone.iter().any(|g| Rc::ptr_eq(l, g)));
        }
    }

    /// Show the dialog of a file input that was clicked
    fn ask_for_files(&self) {
        let mut doc = self.dom.doc.borrow_mut();
        let Some(node) = doc.take_file_request() else {
            return;
        };
        let attr = |name: LocalName| Some(doc.get_node(node)?.attr(name)?.to_string());
        let mut dialog = crate::FileDialog::new();
        if attr(local_name!("multiple")).is_some() {
            dialog = dialog.multiple();
        }
        if let Some(accept) = attr(local_name!("accept")) {
            dialog = dialog.accept(&accept);
        }
        let (handle, page) = (self.core.handle.clone(), self.core.page.get());
        self.core.pool.spawn(move || match dialog.open() {
            Ok(files) => handle.send(Message::Files(page, node, files)),
            Err(error) => eprintln!("palmor: {error}"),
        });
    }

    fn flush_events(&mut self) -> bool {
        self.ask_for_files();
        #[cfg(feature = "js")]
        return self.js.flush_events();
        #[cfg(not(feature = "js"))]
        {
            if !self.dom.doc.borrow().has_pending_events() {
                return false;
            }
            let mut doc = self.dom.doc.clone();
            EventDriver::new(
                &mut doc,
                RustHandler {
                    core: &self.core,
                    dom: &self.dom,
                },
            )
            .flush_pending_events();
            true
        }
    }
}

/// Run the handlers registered with `App::on` for one event
pub(crate) fn run_rules(
    core: &Rc<Core>,
    dom: &Dom,
    chain: &[NodeId],
    event: &DomEvent,
    state: &mut EventState,
) {
    let kind = event.name();
    let rules: Vec<_> = core
        .rules
        .borrow()
        .iter()
        .filter(|r| r.kind == kind)
        .cloned()
        .collect();
    if rules.is_empty() {
        return;
    }
    let current = CurrentEvent {
        event,
        current: Cell::new(event.target),
        prevented: Cell::new(false),
        stopped: Cell::new(false),
    };
    let cx = Cx {
        core,
        dom,
        event: Some(&current),
        now: Duration::ZERO,
    };
    // Like event delegation: from the target outwards, each rule on every match
    for &node in chain {
        if current.stopped.get() {
            break;
        }
        current.current.set(node);
        for rule in &rules {
            // An earlier handler may have removed the node
            let matches = {
                let doc = dom.doc.borrow();
                doc.get_node(node).is_some()
                    && doc.matches_selector(node, &rule.selector).unwrap_or(false)
            };
            if matches && let Ok(mut run) = rule.run.try_borrow_mut() {
                run(&cx);
            }
        }
    }
    if current.prevented.get() {
        state.prevent_default();
    }
}

#[cfg_attr(feature = "js", allow(dead_code))]
struct RustHandler<'a> {
    core: &'a Rc<Core>,
    dom: &'a Dom,
}

impl EventHandler for RustHandler<'_> {
    fn handle_event(
        &mut self,
        chain: &[NodeId],
        event: &mut DomEvent,
        _: &mut dyn Document,
        state: &mut EventState,
    ) {
        run_rules(self.core, self.dom, chain, event, state);
    }
}

impl Document for PalmorDocument {
    fn inner(&self) -> DocGuard<'_> {
        DocGuard::RefCell(self.dom.doc.borrow())
    }

    fn inner_mut(&mut self) -> DocGuardMut<'_> {
        DocGuardMut::RefCell(self.dom.doc.borrow_mut())
    }

    fn handle_ui_event(&mut self, event: UiEvent) {
        #[cfg(feature = "js")]
        self.js.handle_ui_event(event);
        #[cfg(not(feature = "js"))]
        {
            let mut doc = self.dom.doc.clone();
            EventDriver::new(
                &mut doc,
                RustHandler {
                    core: &self.core,
                    dom: &self.dom,
                },
            )
            .handle_ui_event(event);
        }
    }

    fn poll(&mut self, _: Option<TaskContext>) -> bool {
        self.drain_messages();
        self.flush_events()
    }

    fn resolve_and_settle(&mut self, now: Timestamp, waker: Option<&Waker>) {
        self.resolve_until_settled(now, waker);
        #[cfg(feature = "js")]
        self.js.show_canvases();
    }
}

impl PalmorDocument {
    fn resolve_until_settled(&mut self, now: Timestamp, waker: Option<&Waker>) {
        if let Clock::Virtual(clock) = &self.clock {
            clock.set(now.since_origin());
            self.run_timers();
        }
        #[cfg(feature = "js")]
        if self.js.wants_frame() {
            self.js.run_frame();
        }
        {
            let mut doc = self.dom.doc.borrow_mut();
            doc.resolve_frame(now);
            #[cfg(feature = "js")]
            if self.seen_viewport.as_ref() != Some(doc.viewport()) {
                self.seen_viewport = Some(doc.viewport().clone());
                drop(doc);
                self.js.check_media();
            }
        }
        self.update_lists();
        // Handlers of events that layout has queued may change the page again. The limit
        // stops a page that never settles; the rest is done in the next frame.
        for _ in 0..4 {
            let had_events = self.flush_events();
            #[cfg(feature = "js")]
            self.js.after_layout();
            if !had_events && !self.dom.doc.borrow().has_pending_events() {
                self.dom.doc.borrow_mut().resolve_at_frame_time();
                return;
            }
            self.dom.doc.borrow_mut().resolve_at_frame_time();
        }
        if let Some(waker) = waker {
            waker.wake_by_ref();
        }
    }
}
