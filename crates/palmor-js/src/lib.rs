//! JavaScript for palmor: DOM and web APIs on top of `blitz-dom`, running on QuickJS.
//!
//! The design keeps JS thin. Everything heavy (selectors, HTML parsing, style, layout) is a
//! native function; the prelude in `src/js` only implements DOM semantics on top. Parts of
//! this crate are ported from Blitz's `blitz-vibey-script` (MIT OR Apache-2.0, DioxusLabs).

mod canvas;
mod events;
mod inner_text;
#[cfg(feature = "media")]
mod media;
mod natives;
mod runtime;
mod value;

pub use runtime::{
    Clock, DomLink, FetchRequest, FetchResponse, Host, JsRuntime, LogLevel, Part, RuntimeOptions,
    SocketCall, WindowCommand,
};
pub use value::{Args, Reply};
