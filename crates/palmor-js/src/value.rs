//! Values that cross the JS/Rust boundary.

use rquickjs::{ArrayBuffer, Ctx, Exception, FromJs, IntoJs, Object, Result, TypedArray, Value};
use serde_json::{Map, Number, Value as Json};

/// Arguments of a command: plain data plus top-level binary buffers, which are
/// moved as bytes and never go through JSON.
#[derive(Debug, Default)]
pub struct Args {
    pub data: Map<String, Json>,
    pub blobs: Vec<(String, Vec<u8>)>,
}

/// A successful result of a command
#[derive(Debug, Clone)]
pub enum Reply {
    Json(Json),
    Bytes(Vec<u8>),
}

/// The contents of a buffer. The slice must be dropped before JS code runs again.
pub(crate) fn buffer_bytes<'a>(buffer: &'a ArrayBuffer<'_>) -> &'a [u8] {
    // SAFETY: callers copy or encode the bytes without calling into JS
    unsafe { buffer.as_bytes() }.unwrap_or_default()
}

pub(crate) fn bytes_of(value: &Value<'_>) -> Option<Vec<u8>> {
    let object = value.as_object()?;
    if let Some(buffer) = ArrayBuffer::from_object(object.clone()) {
        return Some(buffer_bytes(&buffer).to_vec());
    }
    if let Ok(array) = TypedArray::<u8>::from_object(object.clone()) {
        // SAFETY: the bytes are copied before any JS code can run and detach the buffer
        return unsafe { array.as_bytes() }.map(<[u8]>::to_vec);
    }
    None
}

/// Convert a JS value by walking it (no JSON text in between)
pub(crate) fn to_json<'js>(
    ctx: &Ctx<'js>,
    value: &Value<'js>,
    path: &str,
    depth: u32,
) -> Result<Json> {
    if depth > 64 {
        return Err(Exception::throw_type(
            ctx,
            &format!("{path}: the value is nested too deeply (or is cyclic)"),
        ));
    }
    if value.is_null() || value.is_undefined() {
        return Ok(Json::Null);
    }
    if let Some(b) = value.as_bool() {
        return Ok(Json::Bool(b));
    }
    if let Some(i) = value.as_int() {
        return Ok(Json::Number(i.into()));
    }
    if let Some(f) = value.as_float() {
        // Integers above i32 arrive as doubles; keep them integral for serde
        if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
            return Ok(Json::Number((f as i64).into()));
        }
        return Ok(Number::from_f64(f).map_or(Json::Null, Json::Number));
    }
    if let Some(s) = value.as_string() {
        return Ok(Json::String(s.to_string()?));
    }
    if let Some(array) = value.as_array() {
        let items = (0..array.len())
            .map(|i| {
                to_json(
                    ctx,
                    &array.get::<Value>(i)?,
                    &format!("{path}[{i}]"),
                    depth + 1,
                )
            })
            .collect::<Result<_>>()?;
        return Ok(Json::Array(items));
    }
    if value.is_function() || value.is_symbol() {
        return Err(Exception::throw_type(
            ctx,
            &format!("{path}: functions and symbols cannot be sent to Rust"),
        ));
    }
    if bytes_of(value).is_some() {
        return Err(Exception::throw_type(
            ctx,
            &format!("{path}: binary data must be a top-level argument of the command"),
        ));
    }
    if let Some(object) = value.as_object() {
        let to_json_fn: Value = object.get("toJSON")?;
        if let Some(f) = to_json_fn.as_function() {
            let plain: Value = f.call((rquickjs::function::This(object.clone()),))?;
            return to_json(ctx, &plain, path, depth + 1);
        }
        return Ok(Json::Object(object_to_map(ctx, object, path, depth)?));
    }
    Err(Exception::throw_type(
        ctx,
        &format!("{path}: this value cannot be sent to Rust"),
    ))
}

fn object_to_map<'js>(
    ctx: &Ctx<'js>,
    object: &Object<'js>,
    path: &str,
    depth: u32,
) -> Result<Map<String, Json>> {
    let mut map = Map::new();
    for entry in object.props::<String, Value>() {
        let (key, value) = entry?;
        if !value.is_undefined() {
            let json = to_json(ctx, &value, &format!("{path}.{key}"), depth + 1)?;
            map.insert(key, json);
        }
    }
    Ok(map)
}

impl<'js> FromJs<'js> for Args {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> Result<Self> {
        let mut args = Args::default();
        if value.is_null() || value.is_undefined() {
            return Ok(args);
        }
        let Some(object) = value.as_object().filter(|_| !value.is_array()) else {
            return Err(Exception::throw_type(
                ctx,
                "command arguments must be an object, like { by: 1 }",
            ));
        };
        for entry in object.props::<String, Value>() {
            let (key, value) = entry?;
            if let Some(bytes) = bytes_of(&value) {
                args.blobs.push((key, bytes));
            } else if !value.is_undefined() {
                let json = to_json(ctx, &value, &key, 0)?;
                args.data.insert(key, json);
            }
        }
        Ok(args)
    }
}

pub(crate) struct JsonRef<'a>(pub &'a Json);

impl<'js> IntoJs<'js> for JsonRef<'_> {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self.0 {
            Json::Null => Ok(Value::new_null(ctx.clone())),
            Json::Bool(b) => b.into_js(ctx),
            Json::Number(n) => match n.as_i64().and_then(|i| i32::try_from(i).ok()) {
                Some(i) => i.into_js(ctx),
                None => n.as_f64().unwrap_or(f64::NAN).into_js(ctx),
            },
            Json::String(s) => s.as_str().into_js(ctx),
            Json::Array(items) => {
                let array = rquickjs::Array::new(ctx.clone())?;
                for (i, item) in items.iter().enumerate() {
                    array.set(i, JsonRef(item))?;
                }
                array.into_js(ctx)
            }
            Json::Object(map) => {
                let object = Object::new(ctx.clone())?;
                for (key, value) in map {
                    object.set(key.as_str(), JsonRef(value))?;
                }
                object.into_js(ctx)
            }
        }
    }
}

impl<'js> IntoJs<'js> for Reply {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self {
            Reply::Json(json) => JsonRef(&json).into_js(ctx),
            Reply::Bytes(bytes) => ArrayBuffer::new(ctx.clone(), bytes)?.into_js(ctx),
        }
    }
}
