//! What JavaScript can ask of the app.

use crate::command::{Call, Reply};
use crate::core::{Core, Message};
use crate::cx::Dom;
use crate::document::run_rules;
use crate::net;
use blitz_dom::{BaseDocument, NodeId};
use blitz_traits::events::{DomEvent, EventState};
use palmor_js::{Args, DomLink, FetchRequest, Host, LogLevel, WindowCommand};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use url::Url;

pub(crate) struct AppHost {
    pub core: Rc<Core>,
    pub doc: Rc<RefCell<BaseDocument>>,
    pub lists: crate::list::Lists,
    pub page: u32,
}

impl From<Reply> for palmor_js::Reply {
    fn from(reply: Reply) -> Self {
        match reply {
            Reply::Json(value) => palmor_js::Reply::Json(value),
            Reply::Bytes(bytes) => palmor_js::Reply::Bytes(bytes),
        }
    }
}

/// The options that JavaScript gives to `dialog.open` and `dialog.save`
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DialogOptions {
    title: String,
    name: Option<String>,
    folder: Option<String>,
    /// `{ Pictures: ["png", "jpg"] }`
    filters: serde_json::Map<String, serde_json::Value>,
    multiple: bool,
    directory: bool,
}

fn dialog(
    command: &str,
    options: serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<std::path::PathBuf>, String> {
    let options: DialogOptions =
        serde_json::from_value(options.into()).map_err(|e| format!("dialog: {e}"))?;
    let mut dialog = crate::FileDialog::new().title(&options.title);
    if let Some(name) = &options.name {
        dialog = dialog.name(name);
    }
    if let Some(folder) = options.folder {
        dialog = dialog.folder(folder);
    }
    for (name, extensions) in options.filters {
        let extensions: Vec<String> = serde_json::from_value(extensions)
            .map_err(|e| format!("dialog: the filter {name:?}: {e}"))?;
        dialog = dialog.filter(&name, &extensions);
    }
    if options.multiple {
        dialog = dialog.multiple();
    }
    if options.directory {
        dialog = dialog.directory();
    }
    if command == "palmor:save" {
        return Ok(dialog.save()?.into_iter().collect());
    }
    dialog.open()
}

/// File and process access behind [`Permissions`](crate::Permissions). Runs on a worker.
fn builtin(
    command: &str,
    mut args: Args,
    core: &crate::Permissions,
    app: &str,
) -> Option<Result<palmor_js::Reply, String>> {
    let mut text = |key: &str| match args.data.remove(key) {
        Some(serde_json::Value::String(s)) => Ok(s),
        _ => Err(format!("argument {key:?} must be a string")),
    };
    let result = match command {
        "palmor:read" => text("path").and_then(|path| {
            let real = core.check_read(Path::new(&path))?;
            std::fs::read(real)
                .map(palmor_js::Reply::Bytes)
                .map_err(|e| format!("{path}: {e}"))
        }),
        "palmor:write" => text("path").and_then(|path| {
            let real = core.check_write(Path::new(&path))?;
            let data = args
                .blobs
                .pop()
                .map(|(_, bytes)| bytes)
                .ok_or("argument \"data\" is missing")?;
            std::fs::write(real, data)
                .map(|()| palmor_js::Reply::Json(().into()))
                .map_err(|e| format!("{path}: {e}"))
        }),
        "palmor:notify" => core.check_notifications().and_then(|()| {
            crate::notify(app, &text("title")?, &text("body")?)?;
            Ok(palmor_js::Reply::Json(().into()))
        }),
        "palmor:open" | "palmor:save" => dialog(command, args.data).map(|paths| {
            paths.iter().for_each(|path| core.choose(path));
            palmor_js::Reply::Json(paths.iter().map(|p| p.to_string_lossy()).collect())
        }),
        "palmor:run" => text("program").and_then(|program| {
            core.check_program(&program)?;
            let list = args.data.remove("args").unwrap_or_default();
            let list: Vec<String> = match list {
                serde_json::Value::Null => vec![],
                list => {
                    serde_json::from_value(list).map_err(|e| format!("argument \"args\": {e}"))?
                }
            };
            let output = std::process::Command::new(&program)
                .args(list)
                .stdin(std::process::Stdio::null())
                .output();
            let output = output.map_err(|e| format!("{program}: {e}"))?;
            Ok(palmor_js::Reply::Json(serde_json::json!({
                "code": output.status.code(),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr),
            })))
        }),
        _ => return None,
    };
    Some(result)
}

impl Host for AppHost {
    #[cfg(feature = "media")]
    fn media_waker(&self) -> (bool, Box<dyn Fn() + Send + Sync>) {
        // Tests have no window, and should be silent
        let audible = self.core.handle.0.proxy.get().is_some();
        let (handle, page) = (self.core.handle.clone(), self.page);
        (audible, Box::new(move || handle.send(Message::Media(page))))
    }

    fn load_script(&self, url: &Url) -> Result<String, String> {
        let bytes = net::read_local(self.core.assets.as_ref(), url)?;
        String::from_utf8(bytes).map_err(|_| format!("{url} is not UTF-8 text"))
    }

    fn invoke(
        &self,
        call: u32,
        name: &str,
        args: Args,
    ) -> Option<Result<palmor_js::Reply, String>> {
        let handle = self.core.handle.clone();
        let page = self.page;
        if name.starts_with("palmor:") {
            let (name, permissions) = (name.to_string(), self.core.permissions.clone());
            let app = self.core.id.clone();
            self.core.pool.spawn(move || {
                let result = builtin(&name, args, &permissions, &app);
                let result = result.unwrap_or_else(|| Err(format!("unknown command {name:?}")));
                handle.send(Message::Settle { page, call, result });
            });
            return None;
        }
        let Some(command) = self.core.commands.get(name).copied() else {
            let mut known: Vec<_> = self.core.commands.keys().copied().collect();
            known.sort_unstable();
            return Some(Err(format!(
                "unknown command {name:?}. Registered with App::commands: [{}]",
                known.join(", ")
            )));
        };
        let request = Call {
            data: args.data,
            blobs: args.blobs,
            app: handle.clone(),
        };
        let explain = move |e| format!("command {:?}: {e}", command.name);
        if command.inline {
            return Some(command.run(request).map(Into::into).map_err(explain));
        }
        self.core.pool.spawn(move || {
            let result = command.run(request).map(Into::into).map_err(explain);
            handle.send(Message::Settle { page, call, result });
        });
        None
    }

    fn emit(&self, name: &str, payload: serde_json::Value) {
        // Delivered from the event loop, so a listener never runs inside a JS call
        let name = name.to_string();
        self.core.handle.run(move |cx| {
            let listeners: Vec<_> = cx
                .core
                .listeners
                .borrow()
                .iter()
                .filter(|l| l.0 == name)
                .map(|l| l.1.clone())
                .collect();
            if listeners.is_empty() {
                eprintln!("palmor: nothing in Rust listens to the event {name:?}");
            }
            for listener in listeners {
                listener(cx, payload.clone());
            }
        });
    }

    fn fetch(&self, call: u32, request: FetchRequest) -> Result<(), String> {
        if !matches!(request.url.scheme(), "http" | "https") {
            let (page, result) = (self.page, self.fetch_local(&request.url));
            let answer = Message::Fetched { page, call, result };
            self.core.handle.send(answer);
            return Ok(());
        }
        self.core.permissions.check_url(&request.url)?;
        self.fetch_http(call, request)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, String> {
        let real = self.core.permissions.check_read(path)?;
        std::fs::read(real).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn storage_load(&self) -> Vec<(String, String)> {
        self.core.storage.borrow().clone()
    }

    fn storage_save(&self, items: Vec<(String, String)>) {
        *self.core.storage.borrow_mut() = items;
        self.core.storage_changed.set(true);
    }

    fn log(&self, level: LogLevel, message: &str) {
        match level {
            LogLevel::Log => println!("{message}"),
            LogLevel::Debug if cfg!(debug_assertions) => println!("{message}"),
            LogLevel::Debug => {}
            LogLevel::Warn => eprintln!("warning: {message}"),
            LogLevel::Error => eprintln!("error: {message}"),
        }
    }

    fn window(&self, command: WindowCommand) {
        let shell = self.doc.borrow().shell_provider.clone();
        match command {
            WindowCommand::Minimize => shell.set_window_minimized(true),
            WindowCommand::ToggleMaximize => {
                shell.set_window_maximized(!shell.is_window_maximized())
            }
            WindowCommand::Close => shell.request_window_close(),
            WindowCommand::Drag => shell.drag_window(),
            WindowCommand::Decorate(on) => shell.set_window_decorations(on),
            WindowCommand::Reload => self.core.handle.send(Message::Reload),
        }
    }

    fn open_external(&self, url: &str) {
        if let Ok(url) = Url::parse(url) {
            net::open_external(&self.core.permissions, &url);
        }
    }

    fn after_event(
        &self,
        link: &DomLink,
        chain: &[NodeId],
        event: &mut DomEvent,
        state: &mut EventState,
    ) {
        let dom = Dom {
            doc: self.doc.clone(),
            link: Some(link.clone()),
            lists: self.lists.clone(),
        };
        run_rules(&self.core, &dom, chain, event, state);
    }
}

impl AppHost {
    fn fetch_local(&self, url: &Url) -> Result<palmor_js::FetchResponse, String> {
        let body = net::read_local(self.core.assets.as_ref(), url)?;
        Ok(palmor_js::FetchResponse {
            status: 200,
            url: url.to_string(),
            headers: vec![],
            body,
        })
    }
}

impl AppHost {
    #[cfg(feature = "http")]
    fn fetch_http(&self, call: u32, request: FetchRequest) -> Result<(), String> {
        let handle = self.core.handle.clone();
        let page = self.page;
        self.core.pool.spawn(move || {
            let mut http = net::http::agent().request_url(&request.method, &request.url);
            for (name, value) in &request.headers {
                http = http.set(name, value);
            }
            let sent = match request.body {
                Some(body) => http.send_bytes(&body),
                None => http.call(),
            };
            let result = match sent {
                Ok(response) | Err(ureq::Error::Status(_, response)) => {
                    let status = response.status();
                    let names = response.headers_names();
                    let headers = names
                        .iter()
                        .filter_map(|n| Some((n.clone(), response.header(n)?.to_string())))
                        .collect();
                    net::http::read(response).map(|body| palmor_js::FetchResponse {
                        status,
                        url: request.url.to_string(),
                        headers,
                        body,
                    })
                }
                Err(error) => Err(error.to_string()),
            };
            handle.send(Message::Fetched { page, call, result });
        });
        Ok(())
    }

    #[cfg(not(feature = "http"))]
    fn fetch_http(&self, _: u32, _: FetchRequest) -> Result<(), String> {
        Err("network access needs the `http` feature of palmor".into())
    }
}
