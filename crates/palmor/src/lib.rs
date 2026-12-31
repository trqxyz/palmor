//! palmor: lightweight desktop apps with HTML and CSS, without a WebView.
//!
//! The UI is HTML and CSS. The logic is JavaScript, Rust, or both:
//!
//! ```no_run
//! use std::sync::atomic::{AtomicI64, Ordering};
//!
//! #[derive(Default)]
//! struct Count(AtomicI64);
//!
//! // Called from JavaScript: `await invoke("add", { by: 1 })`
//! #[palmor::command]
//! fn add(by: i64, count: palmor::State<Count>) -> i64 {
//!     count.0.fetch_add(by, Ordering::Relaxed) + by
//! }
//!
//! fn main() -> Result<(), palmor::Error> {
//!     palmor::App::new("com.example.counter")
//!         .html("<button id=inc>+1</button> <output id=out>0</output>")
//!         .manage(Count::default())
//!         .commands(palmor::commands![add])
//!         // Or handle the event in Rust, without any JavaScript
//!         .on("#inc", "click", |cx| {
//!             let n = cx.state::<Count>().0.fetch_add(1, Ordering::Relaxed) + 1;
//!             cx.query("#out").set_text(n);
//!         })
//!         .run()
//! }
//! ```

mod app;
mod assets;
mod command;
mod core;
mod cx;
mod desktop;
mod document;
#[cfg(feature = "js")]
mod host;
mod list;
mod net;
mod permissions;
mod pool;
#[cfg(all(feature = "http", feature = "js"))]
mod socket;

pub use app::{App, Error, Window};
pub use assets::Assets;
pub use command::{Bytes, Command, State};
pub use core::AppHandle;
pub use cx::{Cx, Element, Elements};
pub use desktop::{FileDialog, notify};
pub use document::PalmorDocument;
pub use list::List;
pub use palmor_macros::{assets, command, commands};
pub use permissions::Permissions;
pub use serde_json::{Value, json};

#[doc(hidden)]
pub mod __private {
    pub use crate::command::{
        Arg, Out, ReplyBytes, ReplyBytesResult, ReplyPlain, ReplyResult, TakePlain, TakeSpecial,
    };
    pub use pollster::block_on;
}
