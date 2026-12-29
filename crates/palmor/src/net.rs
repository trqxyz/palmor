//! Loads page resources: embedded files, `data:` URLs and allowed origins.

use crate::assets::Assets;
use crate::core::{AppHandle, Message};
use crate::permissions::Permissions;
use crate::pool::Pool;
use blitz_traits::navigation::{NavigationOptions, NavigationProvider};
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use url::Url;

pub(crate) struct Net {
    pub assets: Option<Assets>,
    #[cfg_attr(not(feature = "http"), allow(dead_code))]
    pub pool: Pool,
    pub permissions: Permissions,
}

pub(crate) fn read_local(assets: Option<&Assets>, url: &Url) -> Result<Vec<u8>, String> {
    match url.scheme() {
        "palmor" => {
            let path = percent_decode(url.path());
            assets
                .and_then(|a| a.get(&path))
                .map(|bytes| bytes.into_owned())
                .ok_or_else(|| format!("{path} is not in the app's assets"))
        }
        "data" => {
            let url = data_url::DataUrl::process(url.as_str())
                .map_err(|e| format!("bad data URL: {e:?}"))?;
            url.decode_to_vec()
                .map(|(bytes, _)| bytes)
                .map_err(|e| format!("bad data URL: {e:?}"))
        }
        scheme => Err(format!("cannot load {scheme}: URLs")),
    }
}

fn percent_decode(text: &str) -> String {
    let query = format!("x={}", text.replace('+', "%2B"));
    url::form_urlencoded::parse(query.as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

impl NetProvider for Net {
    fn fetch(&self, _: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = request.url;
        if matches!(url.scheme(), "http" | "https") {
            if let Err(error) = self.permissions.check_url(&url) {
                eprintln!("palmor: {error}");
                return handler.error(url.into(), error);
            }
            #[cfg(feature = "http")]
            return self.pool.spawn(move || match http::get(&url) {
                Ok(bytes) => handler.bytes(url.into(), bytes.into()),
                Err(error) => {
                    eprintln!("palmor: {error}");
                    handler.error(url.into(), error);
                }
            });
            #[cfg(not(feature = "http"))]
            return handler.error(url.into(), "enable the `http` feature of palmor".into());
        }
        match read_local(self.assets.as_ref(), &url) {
            Ok(bytes) => handler.bytes(url.into(), Bytes::from(bytes)),
            Err(error) => {
                eprintln!("palmor: {error}");
                handler.error(url.into(), error);
            }
        }
    }
}

#[cfg(feature = "http")]
pub(crate) mod http {
    use std::io::Read;
    use std::sync::OnceLock;
    use std::time::Duration;
    use url::Url;

    const MAX_BODY: u64 = 256 << 20;

    /// Redirects are not followed: they could lead to an origin that is not allowed
    pub fn agent() -> &'static ureq::Agent {
        static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
        AGENT.get_or_init(|| {
            ureq::AgentBuilder::new()
                .redirects(0)
                .timeout_connect(Duration::from_secs(20))
                .build()
        })
    }

    pub fn read(response: ureq::Response) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        response
            .into_reader()
            .take(MAX_BODY)
            .read_to_end(&mut body)
            .map_err(|e| e.to_string())?;
        Ok(body)
    }

    pub fn get(url: &Url) -> Result<Vec<u8>, String> {
        read(
            agent()
                .request_url("GET", url)
                .call()
                .map_err(|e| e.to_string())?,
        )
    }
}

pub(crate) struct Navigation(pub AppHandle);

impl NavigationProvider for Navigation {
    fn navigate_to(&self, options: NavigationOptions) {
        self.0.send(Message::Navigate(options.url));
    }
}

/// Open a link in the default browser
pub(crate) fn open_external(permissions: &Permissions, url: &Url) {
    if let Err(error) = permissions.check_link(url) {
        eprintln!("palmor: {error}");
        return;
    }
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        })
    };
    match command.arg(url.as_str()).spawn() {
        // Reap the child when it is done
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => eprintln!("palmor: cannot open {url}: {error}"),
    }
}
