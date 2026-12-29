//! Commands: Rust functions that JavaScript calls by name.

use crate::core::AppHandle;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::cell::Cell;
use std::fmt::Display;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::Arc;

/// Binary data. As an argument it accepts an `ArrayBuffer` or a `Uint8Array`, as a result it
/// arrives as an `ArrayBuffer`. It never goes through JSON.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bytes(pub Vec<u8>);

/// A value shared by the whole app, registered with [`App::manage`](crate::App::manage)
pub struct State<T>(pub(crate) Arc<T>);

impl<T> Deref for State<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// The result of a command on its way to JavaScript
#[derive(Clone, Debug)]
pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

/// One call with its arguments
pub struct Call {
    pub(crate) data: Map<String, Value>,
    pub(crate) blobs: Vec<(String, Vec<u8>)>,
    pub(crate) app: AppHandle,
}

type Run = fn(&mut Call) -> Result<Reply, String>;

/// A function marked with `#[palmor::command]`, see [`commands!`](crate::commands!)
#[derive(Clone, Copy)]
pub struct Command {
    pub(crate) name: &'static str,
    pub(crate) inline: bool,
    run: Run,
}

impl Command {
    #[doc(hidden)]
    pub const fn __new(name: &'static str, inline: bool, run: Run) -> Self {
        Self { name, inline, run }
    }

    pub(crate) fn run(&self, mut call: Call) -> Result<Reply, String> {
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.run)(&mut call)));
        result.unwrap_or_else(|panic| {
            let text = panic.downcast_ref::<String>().map(String::as_str);
            let text = text
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown reason");
            Err(format!("command {:?} panicked: {text}", self.name))
        })
    }
}

fn camel_case(name: &str) -> String {
    let mut upper = false;
    let mut out = String::new();
    for c in name.chars() {
        if c == '_' {
            upper = true;
        } else if std::mem::take(&mut upper) {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

// Arguments and results pick their conversion by type. `&&Arg<T>` finds `TakeSpecial` first
// and falls back to `TakePlain`, because method lookup removes one reference at a time.

pub struct Arg<T>(PhantomData<T>);
impl<T> Arg<T> {
    pub const NEW: Self = Self(PhantomData);
}

pub trait FromCall: Sized {
    fn from_call(call: &mut Call, name: &str) -> Result<Self, String>;
}
impl FromCall for Bytes {
    fn from_call(call: &mut Call, name: &str) -> Result<Self, String> {
        let camel = camel_case(name);
        let index = call
            .blobs
            .iter()
            .position(|(key, _)| key == name || *key == camel);
        let index = index
            .ok_or_else(|| format!("argument {camel:?} must be an ArrayBuffer or a Uint8Array"))?;
        Ok(Bytes(call.blobs.swap_remove(index).1))
    }
}
impl FromCall for AppHandle {
    fn from_call(call: &mut Call, _: &str) -> Result<Self, String> {
        Ok(call.app.clone())
    }
}
impl<T: Send + Sync + 'static> FromCall for State<T> {
    fn from_call(call: &mut Call, _: &str) -> Result<Self, String> {
        call.app.try_state().ok_or_else(|| {
            format!(
                "no state of type {}: register it with App::manage",
                std::any::type_name::<T>()
            )
        })
    }
}

pub trait TakeSpecial<T> {
    fn take(&self, call: &mut Call, name: &str) -> Result<T, String>;
}
impl<T: FromCall> TakeSpecial<T> for &Arg<T> {
    fn take(&self, call: &mut Call, name: &str) -> Result<T, String> {
        T::from_call(call, name)
    }
}
pub trait TakePlain<T> {
    fn take(&self, call: &mut Call, name: &str) -> Result<T, String>;
}
impl<T: DeserializeOwned> TakePlain<T> for Arg<T> {
    fn take(&self, call: &mut Call, name: &str) -> Result<T, String> {
        let camel = camel_case(name);
        let value = call.data.remove(name).or_else(|| call.data.remove(&camel));
        let missing = value.is_none();
        // A missing argument is fine for `Option`, which accepts null
        serde_json::from_value(value.unwrap_or(Value::Null)).map_err(|error| match missing {
            true => format!("missing argument {camel:?}"),
            false => format!("argument {camel:?}: {error}"),
        })
    }
}

pub struct Out<T>(Cell<Option<T>>);
impl<T> Out<T> {
    pub fn new(value: T) -> Self {
        Self(Cell::new(Some(value)))
    }
    fn take(&self) -> T {
        self.0.take().expect("a result is converted once")
    }
}

fn to_reply(value: impl Serialize) -> Result<Reply, String> {
    serde_json::to_value(value)
        .map(Reply::Json)
        .map_err(|e| format!("cannot convert the result: {e}"))
}

pub trait ReplyBytesResult {
    fn reply(&self) -> Result<Reply, String>;
}
impl<E: Display> ReplyBytesResult for &&&Out<Result<Bytes, E>> {
    fn reply(&self) -> Result<Reply, String> {
        self.take()
            .map(|b| Reply::Bytes(b.0))
            .map_err(|e| e.to_string())
    }
}
pub trait ReplyBytes {
    fn reply(&self) -> Result<Reply, String>;
}
impl ReplyBytes for &&Out<Bytes> {
    fn reply(&self) -> Result<Reply, String> {
        Ok(Reply::Bytes(self.take().0))
    }
}
pub trait ReplyResult {
    fn reply(&self) -> Result<Reply, String>;
}
impl<T: Serialize, E: Display> ReplyResult for &Out<Result<T, E>> {
    fn reply(&self) -> Result<Reply, String> {
        self.take().map_err(|e| e.to_string()).and_then(to_reply)
    }
}
pub trait ReplyPlain {
    fn reply(&self) -> Result<Reply, String>;
}
impl<T: Serialize> ReplyPlain for Out<T> {
    fn reply(&self) -> Result<Reply, String> {
        to_reply(self.take())
    }
}
