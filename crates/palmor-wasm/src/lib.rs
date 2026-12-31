//! WebAssembly for the pages of palmor: wasmtime compiles to machine code, `wasm.js` in
//! `palmor-js` builds the objects of the standard on top of the functions here.
//!
//! Everything belongs to one store and stays until the page closes, as numbers in lists.

use rquickjs::function::{Args, Rest};
use rquickjs::{ArrayBuffer, BigInt, Coerced, Ctx, Function, Object, Persistent, Value};
use std::cell::{Cell, RefCell, RefMut};
use std::collections::HashMap;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use wasmtime::{
    AsContext, AsContextMut, Engine, Extern, ExternRef, ExternType, Func, FuncType, Global,
    GlobalType, MaybeRooted, Memory, MemoryType, Module, Mutability, Ref, RefType, RootScope,
    Store, StoreContextMut, Table, TableType, Val, ValType,
};

type Data = Weak<State>;

/// Everything that the page has loaded. Call [`State::clear`] before the runtime ends.
pub struct State {
    engine: Engine,
    store: RefCell<Store<Data>>,
    /// Set while a function of the page runs inside of a WebAssembly function
    inner: Cell<Option<NonNull<StoreContextMut<'static, Data>>>>,
    modules: RefCell<Vec<Module>>,
    functions: RefCell<Vec<(Func, FuncType)>>,
    known: RefCell<HashMap<usize, u32>>,
    memories: RefCell<Vec<SharedMemory>>,
    tables: RefCell<Vec<Table>>,
    globals: RefCell<Vec<Global>>,
    /// Functions of the page that WebAssembly calls
    imports: RefCell<Vec<Persistent<Function<'static>>>>,
    /// Values of the page that WebAssembly holds
    values: RefCell<Vec<Option<Persistent<Value<'static>>>>>,
    /// Places in `values` that nobody refers to
    freed: Arc<Mutex<Vec<u32>>>,
    /// What a function of the page has thrown, on its way through WebAssembly
    thrown: RefCell<Option<Persistent<Value<'static>>>>,
    /// Makes a `WebAssembly.RuntimeError`
    error: RefCell<Option<Persistent<Function<'static>>>>,
    /// Finds the function of the page for a number, and the other way around
    wrap: RefCell<Option<Persistent<Function<'static>>>>,
}

struct SharedMemory {
    memory: Memory,
    /// What the page sees, and its size
    buffer: Option<(usize, Persistent<ArrayBuffer<'static>>)>,
}

/// A value of the page inside of WebAssembly
struct Held {
    index: u32,
    freed: Arc<Mutex<Vec<u32>>>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Ok(mut freed) = self.freed.lock() {
            freed.push(self.index);
        }
    }
}

struct View {
    start: *mut u8,
    length: usize,
}

// SAFETY: the page has one thread, and the state never leaves it
unsafe impl Send for View {}
// SAFETY: wasmtime reserves the addresses that a memory can grow into, so it does not move. The
// buffer is detached before its size changes and when the state is cleared.
unsafe impl rquickjs::ArrayBufferSource for View {
    fn as_ptr(&self) -> *mut u8 {
        self.start
    }
    fn len(&self) -> usize {
        self.length
    }
}

type Js<T> = rquickjs::Result<T>;

fn throw<T>(ctx: &Ctx, message: impl std::fmt::Display) -> Js<T> {
    Err(rquickjs::Exception::throw_message(
        ctx,
        &message.to_string(),
    ))
}

impl State {
    pub fn new() -> Rc<Self> {
        let mut config = wasmtime::Config::new();
        config.wasm_reference_types(true);
        let engine = Engine::new(&config).expect("the settings of wasmtime");
        Rc::new_cyclic(|me| State {
            store: RefCell::new(Store::new(&engine, me.clone())),
            engine,
            inner: Cell::default(),
            modules: RefCell::default(),
            functions: RefCell::default(),
            known: RefCell::default(),
            memories: RefCell::default(),
            tables: RefCell::default(),
            globals: RefCell::default(),
            imports: RefCell::default(),
            values: RefCell::default(),
            freed: Arc::default(),
            thrown: RefCell::default(),
            error: RefCell::default(),
            wrap: RefCell::default(),
        })
    }

    /// Let go of everything that belongs to the page
    pub fn clear(&self, ctx: &Ctx) {
        for memory in self.memories.borrow_mut().iter_mut() {
            detach(ctx, memory);
        }
        self.imports.borrow_mut().clear();
        self.values.borrow_mut().clear();
        self.thrown.borrow_mut().take();
        self.error.borrow_mut().take();
        self.wrap.borrow_mut().take();
    }

    fn with<T>(&self, f: impl FnOnce(StoreContextMut<Data>) -> T) -> T {
        match self.inner.get() {
            // SAFETY: `call_page` waits for the page and does not use its store meanwhile
            Some(mut inner) => f(unsafe { inner.as_mut() }.as_context_mut()),
            None => f(self.store.borrow_mut().as_context_mut()),
        }
    }

    fn module(&self, id: usize) -> Module {
        self.modules.borrow()[id].clone()
    }

    fn function_id(&self, store: impl AsContext, f: Func) -> u32 {
        let mut functions = self.functions.borrow_mut();
        let (key, kind) = (f.to_raw(&store) as usize, f.ty(&store));
        *self.known.borrow_mut().entry(key).or_insert_with(|| {
            functions.push((f, kind));
            functions.len() as u32 - 1
        })
    }

    /// The buffers of memories that have grown do not work any more
    fn refresh(&self, ctx: &Ctx, store: impl AsContext) {
        let mut all: RefMut<Vec<_>> = self.memories.borrow_mut();
        for shared in all.iter_mut() {
            if let Some((size, _)) = &shared.buffer
                && *size != shared.memory.data_size(&store)
            {
                detach(ctx, shared);
            }
        }
    }

    // ---- Values ----

    fn hold<'js>(&self, ctx: &Ctx<'js>, value: Value<'js>) -> Held {
        let value = Some(Persistent::save(ctx, value));
        let mut values = self.values.borrow_mut();
        let free = self.freed.lock().unwrap().pop();
        let index = match free {
            Some(index) => {
                values[index as usize] = value;
                index
            }
            None => {
                values.push(value);
                values.len() as u32 - 1
            }
        };
        Held {
            index,
            freed: self.freed.clone(),
        }
    }

    fn to_wasm<'js>(
        &self,
        ctx: &Ctx<'js>,
        store: impl AsContextMut<Data = Data>,
        value: Value<'js>,
        kind: &ValType,
    ) -> Js<Val> {
        // `as_number` has made sure of it
        let number = |value: &Value<'js>| -> Js<f64> { Ok(value.as_number().unwrap_or(f64::NAN)) };
        Ok(match kind {
            ValType::I32 => Val::I32(match value.as_int() {
                Some(n) => n,
                None => {
                    let n = number(&value)?;
                    if n.is_finite() {
                        n.trunc().rem_euclid(4294967296.0) as u32 as i32
                    } else {
                        0
                    }
                }
            }),
            ValType::I64 => match value.into_big_int() {
                Some(n) => Val::I64(n.to_i64()?),
                None => return Err(rquickjs::Exception::throw_type(ctx, "a BigInt is needed")),
            },
            ValType::F32 => Val::F32((number(&value)? as f32).to_bits()),
            ValType::F64 => Val::F64(number(&value)?.to_bits()),
            ValType::V128 => {
                return Err(rquickjs::Exception::throw_type(
                    ctx,
                    "v128 cannot be used by JavaScript",
                ));
            }
            ValType::Ref(kind) => match self.to_ref(ctx, store, value, kind)? {
                Ref::Func(f) => Val::FuncRef(f),
                Ref::Extern(e) => Val::ExternRef(e),
                _ => return throw(ctx, "this kind of reference is not supported"),
            },
        })
    }

    fn to_ref<'js>(
        &self,
        ctx: &Ctx<'js>,
        mut store: impl AsContextMut<Data = Data>,
        value: Value<'js>,
        kind: &RefType,
    ) -> Js<Ref> {
        if kind.heap_type().is_extern() {
            // In JavaScript only `null` is the null reference
            if value.is_null() {
                return Ok(Ref::Extern(None));
            }
            let held = self.hold(ctx, value);
            return match ExternRef::new(store.as_context_mut(), held) {
                Ok(e) => Ok(Ref::Extern(Some(e.into()))),
                Err(e) => throw(ctx, e),
            };
        }
        if value.is_null() {
            return Ok(Ref::Func(None));
        }
        let id = value
            .as_object()
            .and_then(|f| f.get::<_, u32>("$wasm").ok());
        match id.and_then(|id| self.functions.borrow().get(id as usize).map(|f| f.0)) {
            Some(f) => Ok(Ref::Func(Some(f))),
            None => Err(rquickjs::Exception::throw_type(
                ctx,
                "a WebAssembly function or null is needed",
            )),
        }
    }

    fn to_page<'js>(
        &self,
        ctx: &Ctx<'js>,
        store: impl AsContext<Data = Data>,
        value: &Val,
    ) -> Js<Value<'js>> {
        Ok(match value {
            Val::I32(n) => Value::new_int(ctx.clone(), *n),
            Val::I64(n) => BigInt::from_i64(ctx.clone(), *n)?.into_value(),
            Val::F32(n) => Value::new_number(ctx.clone(), f64::from(f32::from_bits(*n))),
            Val::F64(n) => Value::new_number(ctx.clone(), f64::from_bits(*n)),
            Val::FuncRef(None) | Val::ExternRef(None) => Value::new_null(ctx.clone()),
            Val::FuncRef(Some(f)) => {
                let id = self.function_id(store, *f);
                let wrap = self.wrap.borrow().clone();
                let wrap = wrap.expect("wasm.js sets it").restore(ctx)?;
                wrap.call((id,))?
            }
            Val::ExternRef(Some(e)) => {
                let store = store.as_context();
                let held = match e {
                    MaybeRooted::Rooted(e) => e.data(&store).ok().flatten(),
                    MaybeRooted::Unrooted(e) => e.data(&store).ok().flatten(),
                };
                let index = held.and_then(|h| h.downcast_ref::<Held>()).map(|h| h.index);
                let values = self.values.borrow();
                let value = index.and_then(|i| values.get(i as usize)?.clone());
                drop(values);
                match value {
                    Some(value) => value.restore(ctx)?,
                    None => Value::new_undefined(ctx.clone()),
                }
            }
            _ => return throw(ctx, "this kind of value cannot be used by JavaScript"),
        })
    }

    // ---- Calls ----

    /// The page calls a WebAssembly function
    fn call<'js>(&self, ctx: &Ctx<'js>, id: usize, values: Vec<Value<'js>>) -> Js<Value<'js>> {
        let (function, kind) = self.functions.borrow()[id].clone();
        let mut given = values.into_iter();
        let mut values = Vec::with_capacity(kind.params().len());
        for param in kind.params() {
            let value = given.next();
            let value = value.unwrap_or_else(|| Value::new_undefined(ctx.clone()));
            values.push(as_number(value, &param)?);
        }
        self.with(|store| {
            let mut store = RootScope::new(store);
            let mut params = Vec::with_capacity(values.len());
            for (param, value) in kind.params().zip(values) {
                params.push(self.to_wasm(ctx, &mut store, value, &param)?);
            }
            let mut results = vec![Val::I32(0); kind.results().len()];
            let done = function.call(&mut store, &params, &mut results);
            self.refresh(ctx, &store);
            if let Err(e) = done {
                return Err(self.failure(ctx, &e));
            }
            match &results[..] {
                [] => Ok(Value::new_undefined(ctx.clone())),
                [one] => self.to_page(ctx, &store, one),
                many => {
                    let list = rquickjs::Array::new(ctx.clone())?;
                    for (at, value) in many.iter().enumerate() {
                        list.set(at, self.to_page(ctx, &store, value)?)?;
                    }
                    Ok(list.into_value())
                }
            }
        })
    }

    /// What the page has thrown itself, or a `RuntimeError`
    fn failure(&self, ctx: &Ctx, error: &wasmtime::Error) -> rquickjs::Error {
        let thrown = self.thrown.borrow_mut().take();
        let value = match thrown {
            Some(value) => value.restore(ctx),
            None => {
                // The first line of the reason, as browsers say it
                let text = match error.downcast_ref::<wasmtime::Trap>() {
                    Some(trap) => trap.to_string().replace("wasm trap: ", ""),
                    None => error.to_string(),
                };
                let make = self.error.borrow().clone();
                make.expect("wasm.js sets it")
                    .restore(ctx)
                    .and_then(|make| make.call((text,)))
            }
        };
        match value {
            Ok(value) => ctx.throw(value),
            Err(e) => e,
        }
    }

    /// WebAssembly calls a function of the page
    fn call_page(
        &self,
        ctx: &Ctx,
        mut store: StoreContextMut<Data>,
        id: usize,
        kind: &FuncType,
        params: &[Val],
        results: &mut [Val],
    ) -> Js<()> {
        self.refresh(ctx, &store);
        let function = self.imports.borrow()[id].clone().restore(ctx)?;
        let mut args = Args::new(ctx.clone(), params.len());
        for param in params {
            args.push_arg(self.to_page(ctx, &store, param)?)?;
        }
        // The page may call WebAssembly again
        let pointer = NonNull::from(&mut store).cast::<StoreContextMut<'static, Data>>();
        let before = self.inner.replace(Some(pointer));
        let value = function.call_arg::<Value>(args);
        let value = value.and_then(|value| match kind.results().len() {
            1 => as_number(value, &kind.result(0).unwrap()),
            _ => Ok(value),
        });
        self.inner.set(before);
        let value = value?;
        match results {
            [] => {}
            [one] => {
                let kind = kind.result(0).unwrap();
                *one = self.to_wasm(ctx, &mut store, value, &kind)?;
            }
            many => {
                let list: Vec<Value> = value.get()?;
                if list.len() != many.len() {
                    return throw(ctx, "a function returned another number of values");
                }
                for ((out, value), kind) in many.iter_mut().zip(list).zip(kind.results()) {
                    *out = self.to_wasm(ctx, &mut store, value, &kind)?;
                }
            }
        }
        Ok(())
    }

    /// A function of the page for a WebAssembly module
    fn import<'js>(&self, ctx: &Ctx<'js>, kind: FuncType, function: Function<'js>) -> u32 {
        let id = {
            let mut imports = self.imports.borrow_mut();
            imports.push(Persistent::save(ctx, function));
            imports.len() - 1
        };
        let context = Local(ctx.as_raw());
        let types = kind.clone();
        self.with(|mut store| {
            let f = Func::new(&mut store, kind, move |mut caller, params, results| {
                let context: &Local = &context;
                // SAFETY: WebAssembly runs only while the page calls it, in its context
                let ctx = unsafe { Ctx::from_raw(context.0) };
                let state = caller.data().upgrade().expect("the state is in use");
                let store = caller.as_context_mut();
                let done = state.call_page(&ctx, store, id, &types, params, results);
                done.map_err(|e| {
                    if e.is_exception() {
                        let value = Persistent::save(&ctx, ctx.catch());
                        *state.thrown.borrow_mut() = Some(value);
                    }
                    wasmtime::Error::msg(e.to_string())
                })
            });
            self.function_id(&store, f)
        })
    }
}

struct Local(NonNull<rquickjs::qjs::JSContext>);
// SAFETY: the page has one thread
unsafe impl Send for Local {}
// SAFETY: as above
unsafe impl Sync for Local {}

/// Objects can run code when they become numbers, so this happens before the store is in use
fn as_number<'js>(value: Value<'js>, kind: &ValType) -> Js<Value<'js>> {
    let is_number = matches!(kind, ValType::I32 | ValType::F32 | ValType::F64);
    if is_number && value.as_number().is_none() {
        let ctx = value.ctx().clone();
        return Ok(Value::new_number(ctx, value.get::<Coerced<f64>>()?.0));
    }
    Ok(value)
}

fn detach(ctx: &Ctx, shared: &mut SharedMemory) {
    if let Some((_, buffer)) = shared.buffer.take()
        && let Ok(mut buffer) = buffer.restore(ctx)
    {
        buffer.detach();
    }
}

fn kind_name(kind: &ExternType) -> &'static str {
    match kind {
        ExternType::Func(_) => "function",
        ExternType::Table(_) => "table",
        ExternType::Memory(_) => "memory",
        ExternType::Global(_) => "global",
        _ => "tag",
    }
}

fn value_type(ctx: &Ctx, name: &str) -> Js<ValType> {
    Ok(match name {
        "i32" => ValType::I32,
        "i64" => ValType::I64,
        "f32" => ValType::F32,
        "f64" => ValType::F64,
        "externref" => ValType::EXTERNREF,
        "anyfunc" | "funcref" => ValType::FUNCREF,
        _ => return throw(ctx, format!("unknown type {name}")),
    })
}

/// The functions that `wasm.js` needs
pub fn table<'js>(ctx: &Ctx<'js>, state: &Rc<State>) -> Js<Object<'js>> {
    let t = Object::new(ctx.clone())?;
    macro_rules! define {
        ($($name:ident = |$s:ident, $ctx:ident $(, $arg:ident: $ty:ty)*| -> $ret:ty $body:block)*) => {$(
            t.set(stringify!($name), Function::new(ctx.clone(), {
                let $s = state.clone();
                move |$ctx: Ctx<'js> $(, $arg: $ty)*| -> Js<$ret> { $body }
            })?)?;
        )*};
    }
    define! {
        setup = |s, ctx, error: Function<'js>, wrap: Function<'js>| -> () {
            *s.error.borrow_mut() = Some(Persistent::save(&ctx, error));
            *s.wrap.borrow_mut() = Some(Persistent::save(&ctx, wrap));
            Ok(())
        }
        validate = |s, _ctx, code: ArrayBuffer<'js>| -> bool {
            // SAFETY: no JavaScript runs while the bytes are read
            Ok(Module::validate(&s.engine, unsafe { code.as_bytes() }.unwrap_or_default()).is_ok())
        }
        compile = |s, ctx, code: ArrayBuffer<'js>| -> usize {
            // SAFETY: as above
            let module = Module::from_binary(&s.engine, unsafe { code.as_bytes() }.unwrap_or_default());
            match module {
                Ok(module) => {
                    s.modules.borrow_mut().push(module);
                    Ok(s.modules.borrow().len() - 1)
                }
                Err(e) => throw(&ctx, format!("{e:#}")),
            }
        }
        // [module, name, kind] each
        imports = |s, _ctx, module: usize| -> Vec<Vec<String>> {
            let module = s.module(module);
            Ok(module.imports().map(|i| vec![i.module().into(), i.name().into(), kind_name(&i.ty()).into()]).collect())
        }
        exports = |s, _ctx, module: usize| -> Vec<Vec<String>> {
            let module = s.module(module);
            Ok(module.exports().map(|e| vec![e.name().into(), kind_name(&e.ty()).into()]).collect())
        }
        importFunction = |s, ctx, module: usize, index: usize, f: Function<'js>| -> u32 {
            let module = s.module(module);
            match module.imports().nth(index).map(|i| i.ty()) {
                Some(ExternType::Func(kind)) => Ok(s.import(&ctx, kind, f)),
                _ => throw(&ctx, "this import is not a function"),
            }
        }
        // `given`: the number of every import. Returns the numbers of the exports.
        instantiate = |s, ctx, module: usize, given: Vec<u32>| -> Vec<u32> {
            let module = s.module(module);
            let imports: Vec<Extern> = module.imports().zip(given).map(|(import, id)| {
                let id = id as usize;
                match import.ty() {
                    ExternType::Table(_) => s.tables.borrow()[id].into(),
                    ExternType::Memory(_) => s.memories.borrow()[id].memory.into(),
                    ExternType::Global(_) => s.globals.borrow()[id].into(),
                    _ => s.functions.borrow()[id].0.into(),
                }
            }).collect();
            s.with(|mut store| {
                let instance = wasmtime::Instance::new(&mut store, &module, &imports);
                s.refresh(&ctx, &store);
                let instance = match instance {
                    Ok(instance) => instance,
                    Err(e) if e.is::<wasmtime::Trap>() || s.thrown.borrow().is_some() => {
                        return Err(s.failure(&ctx, &e));
                    }
                    Err(e) => return throw(&ctx, format!("LinkError: {e:#}")),
                };
                let exports: Vec<Extern> = instance.exports(&mut store).map(|e| e.into_extern()).collect();
                Ok(exports.into_iter().map(|e| match e {
                    Extern::Func(f) => s.function_id(&store, f),
                    Extern::Table(t) => push(&s.tables, t),
                    Extern::Global(g) => push(&s.globals, g),
                    Extern::Memory(memory) => {
                        // The same memory is the same object
                        let start = memory.data_ptr(&store);
                        let known = s.memories.borrow().iter().position(|m| m.memory.data_ptr(&store) == start);
                        known.map_or_else(|| push(&s.memories, SharedMemory { memory, buffer: None }), |at| at as u32)
                    }
                    _ => u32::MAX,
                }).collect())
            })
        }
        // The function that the page can call
        callable = |s, ctx, id: usize| -> Function<'js> {
            let s = s.clone();
            Function::new(ctx.clone(), move |ctx: Ctx<'js>, args: Rest<Value<'js>>| s.call(&ctx, id, args.0))
        }
        parameters = |s, _ctx, id: usize| -> usize {
            Ok(s.functions.borrow()[id].1.params().len())
        }
        newMemory = |s, ctx, initial: u32, maximum: Option<u32>| -> u32 {
            match s.with(|store| Memory::new(store, MemoryType::new(initial, maximum)?)) {
                Ok(memory) => Ok(push(&s.memories, SharedMemory { memory, buffer: None })),
                Err(e) => throw(&ctx, e),
            }
        }
        growMemory = |s, ctx, id: usize, pages: u32| -> f64 {
            let memory = s.memories.borrow()[id].memory;
            detach(&ctx, &mut s.memories.borrow_mut()[id]);
            Ok(s.with(|store| memory.grow(store, pages.into())).map_or(-1.0, |old| old as f64))
        }
        memoryBuffer = |s, ctx, id: usize| -> ArrayBuffer<'js> {
            let mut memories = s.memories.borrow_mut();
            let shared = &mut memories[id];
            if let Some((_, buffer)) = &shared.buffer {
                return buffer.clone().restore(&ctx);
            }
            let (start, length) = s.with(|store| (shared.memory.data_ptr(&store), shared.memory.data_size(&store)));
            let buffer = ArrayBuffer::from_source(ctx.clone(), View { start, length })?;
            shared.buffer = Some((length, Persistent::save(&ctx, buffer.clone())));
            Ok(buffer)
        }
        newTable = |s, ctx, kind: String, initial: u32, maximum: Option<u32>, first: Value<'js>| -> u32 {
            let ValType::Ref(kind) = value_type(&ctx, &kind)? else { return throw(&ctx, "not a reference type") };
            let table = s.with(|store| {
                let mut store = RootScope::new(store);
                let first = s.to_ref(&ctx, &mut store, first, &kind)?;
                TableType::new(kind, initial, maximum)
                    .and_then(|kind| Table::new(&mut store, kind, first))
                    .or_else(|e| throw(&ctx, e))
            })?;
            Ok(push(&s.tables, table))
        }
        tableSize = |s, _ctx, id: usize| -> f64 {
            let table = s.tables.borrow()[id];
            Ok(s.with(|store| table.size(&store)) as f64)
        }
        getTable = |s, ctx, id: usize, index: u32| -> Value<'js> {
            let table = s.tables.borrow()[id];
            s.with(|store| {
                let mut store = RootScope::new(store);
                match table.get(&mut store, index.into()) {
                    Some(value) => s.to_page(&ctx, &store, &value.into()),
                    None => Err(rquickjs::Exception::throw_range(&ctx, "the index is outside of the table")),
                }
            })
        }
        setTable = |s, ctx, id: usize, index: u32, value: Value<'js>| -> () {
            let table = s.tables.borrow()[id];
            s.with(|store| {
                let mut store = RootScope::new(store);
                let kind = table.ty(&store).element().clone();
                let value = s.to_ref(&ctx, &mut store, value, &kind)?;
                table.set(&mut store, index.into(), value).map_err(|_| {
                    rquickjs::Exception::throw_range(&ctx, "the index is outside of the table")
                })
            })
        }
        growTable = |s, ctx, id: usize, count: u32, value: Value<'js>| -> f64 {
            let table = s.tables.borrow()[id];
            s.with(|store| {
                let mut store = RootScope::new(store);
                let kind = table.ty(&store).element().clone();
                let value = s.to_ref(&ctx, &mut store, value, &kind)?;
                Ok(table.grow(&mut store, count.into(), value).map_or(-1.0, |old| old as f64))
            })
        }
        newGlobal = |s, ctx, kind: String, mutable: bool, value: Value<'js>| -> u32 {
            let kind = value_type(&ctx, &kind)?;
            let value = as_number(value, &kind)?;
            let global = s.with(|store| {
                let mut store = RootScope::new(store);
                let value = s.to_wasm(&ctx, &mut store, value, &kind)?;
                let mutable = if mutable { Mutability::Var } else { Mutability::Const };
                Global::new(&mut store, GlobalType::new(kind, mutable), value).or_else(|e| throw(&ctx, e))
            })?;
            Ok(push(&s.globals, global))
        }
        getGlobal = |s, ctx, id: usize| -> Value<'js> {
            let global = s.globals.borrow()[id];
            s.with(|store| {
                let mut store = RootScope::new(store);
                let value = global.get(&mut store);
                s.to_page(&ctx, &store, &value)
            })
        }
        setGlobal = |s, ctx, id: usize, value: Value<'js>| -> () {
            let global = s.globals.borrow()[id];
            let kind = s.with(|store| global.ty(&store).content().clone());
            let value = as_number(value, &kind)?;
            s.with(|store| {
                let mut store = RootScope::new(store);
                let value = s.to_wasm(&ctx, &mut store, value, &kind)?;
                global.set(&mut store, value).map_err(|e| rquickjs::Exception::throw_type(&ctx, &e.to_string()))
            })
        }
    }
    Ok(t)
}

fn push<T>(list: &RefCell<Vec<T>>, item: T) -> u32 {
    let mut list = list.borrow_mut();
    list.push(item);
    list.len() as u32 - 1
}
