use crate::assets::{Assets, fingerprint};
use crate::command::Command;
use crate::core::{AppHandle, Core, EventRule, Message};
use crate::cx::Cx;
use crate::document::{Clock, PalmorDocument};
use crate::permissions::Permissions;
use crate::pool::Pool;
use blitz_shell::{
    BlitzApplication, BlitzShellProxy, View, WindowConfig, create_default_event_loop,
};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit_core::application::ApplicationHandler;
use winit_core::event::WindowEvent;
use winit_core::event_loop::{ActiveEventLoop, ControlFlow};
use winit_core::window::{WindowAttributes, WindowId};

#[cfg(all(feature = "cpu", not(feature = "gpu")))]
use anyrender_vello_cpu::VelloCpuWindowRenderer as Renderer;
#[cfg(feature = "gpu")]
use anyrender_vello_gpu::VelloGpuWindowRenderer as Renderer;
#[cfg(not(any(feature = "cpu", feature = "gpu")))]
compile_error!("enable the `cpu` or the `gpu` feature of palmor");

/// Why the app could not run
#[derive(Debug)]
pub struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

/// How the window looks
#[derive(Clone, Debug)]
pub struct Window {
    title: String,
    size: (u32, u32),
    min_size: Option<(u32, u32)>,
    resizable: bool,
    decorations: bool,
    transparent: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            title: String::new(),
            size: (800, 600),
            min_size: None,
            resizable: true,
            decorations: true,
            transparent: false,
        }
    }
}

impl Window {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }
    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.size = (width, height);
        self
    }
    pub fn min_size(mut self, width: u32, height: u32) -> Self {
        self.min_size = Some((width, height));
        self
    }
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    /// The title bar and border drawn by the system
    pub fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }
    pub fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }
}

/// Describes an app. Finish with [`run`](App::run).
pub struct App {
    core: Core,
    window: Window,
}

impl App {
    /// `id` names the app, like `com.example.notes`. It is also the folder of its data.
    pub fn new(id: &str) -> Self {
        let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        assert!(
            !id.is_empty() && !id.starts_with('.') && id.chars().all(valid),
            "invalid app id {id:?}"
        );
        let (sender, inbox) = std::sync::mpsc::channel();
        let core = Core {
            id: id.into(),
            html: None,
            index: "index.html".into(),
            scripts: Vec::new(),
            assets: None,
            permissions: Permissions::none(),
            commands: HashMap::new(),
            handle: AppHandle::new(sender),
            inbox,
            pool: Pool::new(),
            rules: RefCell::default(),
            listeners: RefCell::default(),
            ready: RefCell::default(),
            timers: RefCell::default(),
            page: Cell::new(0),
            reload: Cell::new(false),
            storage: RefCell::default(),
            storage_changed: Cell::new(false),
        };
        Self {
            core,
            window: Window::new(id),
        }
    }

    pub fn window(mut self, window: Window) -> Self {
        self.window = window;
        self
    }

    /// The UI folder: `.assets(palmor::assets!("ui"))`. The page is `index.html`.
    pub fn assets(mut self, assets: Assets) -> Self {
        self.core.assets = Some(assets);
        self
    }

    /// The page as a string instead of a file
    pub fn html(mut self, html: impl Into<String>) -> Self {
        self.core.html = Some(html.into());
        self
    }

    /// Another start page than `index.html`
    pub fn index(mut self, path: &str) -> Self {
        self.core.index = path.trim_start_matches('/').into();
        self
    }

    /// Run a script of the UI folder as a module, without a `<script>` tag in the page
    #[cfg(feature = "js")]
    pub fn script(mut self, path: &str) -> Self {
        self.core.scripts.push(path.into());
        self
    }

    /// Functions that JavaScript may call: `.commands(palmor::commands![load, save])`
    pub fn commands(mut self, commands: impl IntoIterator<Item = Command>) -> Self {
        for command in commands {
            let old = self.core.commands.insert(command.name, command);
            assert!(old.is_none(), "two commands are called {:?}", command.name);
        }
        self
    }

    /// Share a value with commands ([`State`](crate::State)) and handlers ([`Cx::state`])
    pub fn manage<T: Send + Sync + 'static>(self, value: T) -> Self {
        self.core.handle.manage(value);
        self
    }

    /// Handle a DOM event in Rust, for every element that matches now or later
    pub fn on(self, selector: &str, event: &str, f: impl FnMut(&Cx) + 'static) -> Self {
        let rule = EventRule {
            selector: selector.into(),
            kind: event.into(),
            run: RefCell::new(Box::new(f)),
        };
        self.core.rules.borrow_mut().push(Rc::new(rule));
        self
    }

    /// Receive events that JavaScript sends with `emit(name, payload)`
    pub fn listen(self, name: &str, f: impl Fn(&Cx, Value) + 'static) -> Self {
        self.core
            .listeners
            .borrow_mut()
            .push((name.into(), Rc::new(f)));
        self
    }

    /// Run when a page has been parsed, before its scripts. Also after a reload.
    pub fn ready(self, f: impl FnMut(&Cx) + 'static) -> Self {
        self.core.ready.borrow_mut().push(Box::new(f));
        self
    }

    /// What JavaScript may reach outside of the app. Nothing by default.
    pub fn permissions(mut self, permissions: Permissions) -> Self {
        self.core.permissions = permissions;
        self
    }

    /// A handle for other threads
    pub fn handle(&self) -> AppHandle {
        self.core.handle.clone()
    }

    /// The page without a window. Its clock follows the frame times it is given.
    #[cfg(feature = "testing")]
    pub fn into_document(self) -> PalmorDocument {
        PalmorDocument::load(
            Rc::new(self.core),
            self.window.size,
            Clock::Virtual(Rc::default()),
        )
    }

    /// Open the window. Returns when it is closed.
    pub fn run(self) -> Result<(), Error> {
        let started = Instant::now();
        let core = Rc::new(self.core);
        core.load_storage();
        let window = self.window;

        let event_loop = create_default_event_loop();
        let (proxy, receiver) = BlitzShellProxy::new(event_loop.create_proxy());
        let _ = core.handle.0.proxy.set(proxy.clone());

        let page = PalmorDocument::load(core.clone(), window.size, Clock::Real(started));
        if let Some(dir) = core
            .assets
            .and_then(|a| a.dev_dir())
            .filter(|_| core.html.is_none())
        {
            watch(dir, core.handle.clone());
        }
        let size = |(w, h): (u32, u32)| dpi::LogicalSize::new(w, h);
        let mut attributes = WindowAttributes::default()
            .with_title(window.title.clone())
            .with_surface_size(size(window.size))
            .with_resizable(window.resizable)
            .with_decorations(window.decorations)
            .with_transparent(window.transparent);
        if let Some(min) = window.min_size {
            attributes = attributes.with_min_surface_size(size(min));
        }
        let mut shell = BlitzApplication::new(proxy, receiver);
        shell.add_window(WindowConfig::with_attributes(
            Box::new(page) as _,
            Renderer::new(),
            attributes,
        ));
        let runner = Runner {
            shell,
            core: core.clone(),
            size: window.size,
            #[cfg(feature = "frame-times")]
            frame_times: FrameTimes::default(),
        };
        let result = event_loop
            .run_app(Box::new(runner))
            .map_err(|e| Error(e.to_string()));
        core.flush_storage();
        result
    }
}

/// Reload the page when a file of the UI changes (debug builds only)
fn watch(dir: std::path::PathBuf, handle: AppHandle) {
    std::thread::spawn(move || {
        let mut seen = fingerprint(&dir);
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let now = fingerprint(&dir);
            if now != seen {
                // Editors and bundlers write in several steps: wait until it is quiet
                std::thread::sleep(Duration::from_millis(50));
                seen = fingerprint(&dir);
                handle.send(Message::Reload);
            }
        }
    });
}

/// Blitz's window handling plus timers, messages and reloading
struct Runner {
    shell: BlitzApplication<Renderer>,
    core: Rc<Core>,
    size: (u32, u32),
    #[cfg(feature = "frame-times")]
    frame_times: FrameTimes,
}

/// Microseconds that each redraw took
#[cfg(feature = "frame-times")]
#[derive(Default)]
struct FrameTimes(Vec<u128>);

#[cfg(feature = "frame-times")]
impl FrameTimes {
    fn add(&mut self, time: Duration) {
        let Some(path) = std::env::var_os("BENCH_FRAMES") else {
            return;
        };
        self.0.push(time.as_micros());
        if self.0.len().is_multiple_of(30) {
            let lines: Vec<String> = self.0.iter().map(u128::to_string).collect();
            let _ = std::fs::write(path, lines.join("\n"));
        }
    }
}

impl Runner {
    fn page(view: &mut View<Renderer>) -> &mut PalmorDocument {
        view.downcast_doc_mut()
    }

    fn drain(&mut self) {
        for view in self.shell.windows.values_mut() {
            Self::page(view).drain_messages();
            view.poll();
            if self.core.reload.replace(false) {
                let origin = Self::page(view).clock_origin().unwrap_or_else(Instant::now);
                self.core.timers.borrow_mut().clear();
                let page = PalmorDocument::load(self.core.clone(), self.size, Clock::Real(origin));
                view.replace_document(Box::new(page), true);
            }
        }
    }
}

impl ApplicationHandler for Runner {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.shell.can_create_surfaces(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.shell.destroy_surfaces(event_loop);
    }

    fn window_event(&mut self, event_loop: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(feature = "js")]
        if let Some(view) = self.shell.windows.get_mut(&id) {
            match event {
                WindowEvent::Occluded(hidden) => Self::page(view).set_visible(!hidden),
                WindowEvent::Focused(focused) => Self::page(view).set_focused(focused),
                _ => {}
            }
        }
        #[cfg(feature = "frame-times")]
        let redraw = matches!(event, WindowEvent::RedrawRequested).then(Instant::now);
        self.shell.window_event(event_loop, id, event);
        #[cfg(feature = "frame-times")]
        if let Some(start) = redraw {
            self.frame_times.add(start.elapsed());
        }
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.drain();
        self.shell.proxy_wake_up(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        let mut next: Option<Instant> = None;
        for view in self.shell.windows.values_mut() {
            let page = Self::page(view);
            let due = page.run_timers();
            if let (Some(origin), Some(due)) = (page.clock_origin(), due) {
                let at = origin + due;
                next = Some(next.map_or(at, |n| n.min(at)));
            }
        }
        self.core.flush_storage();
        self.shell.about_to_wait(event_loop);
        if let Some(at) = next {
            event_loop.set_control_flow(match event_loop.control_flow() {
                ControlFlow::WaitUntil(other) => ControlFlow::WaitUntil(other.min(at)),
                ControlFlow::Poll => ControlFlow::Poll,
                ControlFlow::Wait => ControlFlow::WaitUntil(at),
            });
        }
    }
}
