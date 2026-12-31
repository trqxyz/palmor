//! State of the app that outlives a page reload.

use crate::assets::Assets;
use crate::command::{Command, State};
use crate::cx::Cx;
use crate::permissions::Permissions;
use crate::pool::Pool;
use blitz_shell::BlitzShellProxy;
use serde_json::Value;
use std::any::{Any, TypeId, type_name};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

/// Work for the window's thread
pub(crate) enum Message {
    Run(Box<dyn FnOnce(&Cx) + Send>),
    Emit(String, Value),
    Navigate(url::Url),
    Reload,
    Theme(blitz_traits::shell::ColorScheme),
    /// A screen reader is running
    #[cfg(feature = "accessibility")]
    ScreenReader,
    /// Chosen for the file input of this page. Empty when the user cancelled.
    Files(u32, blitz_dom::NodeId, Vec<std::path::PathBuf>),
    /// Another copy was started, with these arguments
    Opened(Vec<String>),
    #[cfg(feature = "media")]
    Media(u32),
    #[cfg(feature = "js")]
    Settle {
        page: u32,
        call: u32,
        result: Result<palmor_js::Reply, String>,
    },
    #[cfg(feature = "js")]
    Fetched {
        page: u32,
        call: u32,
        result: Result<palmor_js::FetchResponse, String>,
    },
    /// For the body of a fetch or for a socket
    #[cfg(all(feature = "js", feature = "http"))]
    Part {
        page: u32,
        id: u32,
        part: palmor_js::Part,
    },
}

type AnyState = Arc<dyn Any + Send + Sync>;

pub(crate) struct HandleInner {
    sender: Sender<Message>,
    pub proxy: OnceLock<BlitzShellProxy>,
    states: RwLock<HashMap<TypeId, AnyState>>,
}

/// Reaches the app from any thread. Cheap to clone.
#[derive(Clone)]
pub struct AppHandle(pub(crate) Arc<HandleInner>);

impl AppHandle {
    pub(crate) fn new(sender: Sender<Message>) -> Self {
        Self(Arc::new(HandleInner {
            sender,
            proxy: OnceLock::new(),
            states: RwLock::default(),
        }))
    }

    pub(crate) fn send(&self, message: Message) {
        let _ = self.0.sender.send(message);
        if let Some(proxy) = self.0.proxy.get() {
            proxy.wake_up();
        }
    }

    /// Send an event to JavaScript, where `listen(name, callback)` receives it
    pub fn emit(&self, name: &str, payload: impl serde::Serialize) {
        match serde_json::to_value(payload) {
            Ok(value) => self.send(Message::Emit(name.into(), value)),
            Err(error) => eprintln!("palmor: cannot send the event {name:?}: {error}"),
        }
    }

    /// Run a closure on the window's thread, where the page can be changed
    pub fn run(&self, f: impl FnOnce(&Cx) + Send + 'static) {
        self.send(Message::Run(Box::new(f)));
    }

    /// The value registered with [`App::manage`](crate::App::manage)
    pub fn state<T: Send + Sync + 'static>(&self) -> State<T> {
        self.try_state().unwrap_or_else(|| {
            panic!(
                "no state of type {}: register it with App::manage",
                type_name::<T>()
            )
        })
    }

    pub(crate) fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<T>> {
        let states = self.0.states.read().unwrap();
        states
            .get(&TypeId::of::<T>())?
            .clone()
            .downcast()
            .ok()
            .map(State)
    }

    pub(crate) fn manage<T: Send + Sync + 'static>(&self, value: T) {
        self.0
            .states
            .write()
            .unwrap()
            .insert(TypeId::of::<T>(), Arc::new(value));
    }
}

type Callback = RefCell<Box<dyn FnMut(&Cx)>>;

pub(crate) struct EventRule {
    pub selector: String,
    pub kind: String,
    pub run: Callback,
}

pub(crate) struct Timer {
    pub due: Duration,
    pub every: Option<Duration>,
    pub run: Box<dyn FnMut(&Cx)>,
}

type Ready = Box<dyn FnMut(&Cx)>;
type Opened = Box<dyn Fn(&Cx, Vec<String>)>;
type Listener = Rc<dyn Fn(&Cx, Value)>;

pub(crate) struct Core {
    pub id: String,
    pub html: Option<String>,
    pub index: String,
    #[cfg_attr(not(feature = "js"), allow(dead_code))]
    pub scripts: Vec<String>,
    pub assets: Option<Assets>,
    pub permissions: Permissions,
    pub commands: HashMap<&'static str, Command>,
    pub handle: AppHandle,
    pub inbox: Receiver<Message>,
    pub pool: Pool,
    pub rules: RefCell<Vec<Rc<EventRule>>>,
    pub listeners: RefCell<Vec<(String, Listener)>>,
    pub ready: RefCell<Vec<Ready>>,
    /// Set when only one copy may run
    pub opened: Option<Opened>,
    pub theme: Cell<blitz_traits::shell::ColorScheme>,
    pub timers: RefCell<Vec<Timer>>,
    /// Which load of the page this is. Results for an earlier page are dropped.
    pub page: Cell<u32>,
    pub reload: Cell<bool>,
    /// Bring the window to the front
    pub activate: Cell<bool>,
    #[cfg(feature = "accessibility")]
    pub screen_reader: Cell<bool>,
    /// The localStorage content, written to disk when the app is idle
    pub storage: RefCell<Vec<(String, String)>>,
    pub storage_changed: Cell<bool>,
}

impl Core {
    pub fn base_url(&self) -> url::Url {
        url::Url::parse(&format!("palmor://app/{}", self.index))
            .expect("the index file has a valid name")
    }

    /// Where the app keeps its data
    pub fn data_dir(&self) -> Option<std::path::PathBuf> {
        let home = || std::env::var_os("HOME").map(std::path::PathBuf::from);
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(Into::into)
        } else if cfg!(target_os = "macos") {
            home().map(|h| h.join("Library/Application Support"))
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(Into::into)
                .or_else(|| home().map(|h| h.join(".local/share")))
        };
        base.map(|b: std::path::PathBuf| b.join(&self.id))
    }

    pub fn load_storage(&self) {
        let text = self
            .data_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("localStorage.json")).ok());
        let items = text.and_then(|t| serde_json::from_str(&t).ok());
        *self.storage.borrow_mut() = items.unwrap_or_default();
    }

    pub fn flush_storage(&self) {
        if !self.storage_changed.replace(false) {
            return;
        }
        let Some(dir) = self.data_dir() else { return };
        // Write a new file and swap it in, so a crash never leaves half a file
        let save = || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            let temporary = dir.join("localStorage.json.new");
            std::fs::write(&temporary, serde_json::to_vec(&*self.storage.borrow())?)?;
            std::fs::rename(temporary, dir.join("localStorage.json"))
        };
        if let Err(error) = save() {
            eprintln!(
                "palmor: cannot save localStorage to {}: {error}",
                dir.display()
            );
        }
    }
}
