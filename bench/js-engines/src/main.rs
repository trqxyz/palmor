//! One binary per engine: js-engines <task.js> <iterations> <fn...>
//! Prints JSON: engine start time, script load time, median time per function, RSS.

use std::time::Instant;

trait Engine {
    fn load(&mut self, code: &str);
    fn call(&mut self, name: &str) -> f64;
}

#[cfg(feature = "boa")]
mod imp {
    use boa_engine::{Context, JsString, JsValue, NativeFunction, Source, js_string};
    pub const NAME: &str = "boa";
    pub struct E(Context);
    impl E {
        pub fn new() -> Self {
            let mut c = Context::default();
            let add = NativeFunction::from_fn_ptr(|_, a, c| {
                Ok(JsValue::from(a[0].to_number(c)? + a[1].to_number(c)?))
            });
            c.register_global_callable(js_string!("hostAdd"), 2, add)
                .unwrap();
            E(c)
        }
    }
    impl super::Engine for E {
        fn load(&mut self, code: &str) {
            self.0.eval(Source::from_bytes(code)).unwrap();
            self.0.run_jobs().unwrap();
        }
        fn call(&mut self, name: &str) -> f64 {
            let f = self
                .0
                .global_object()
                .get(JsString::from(name), &mut self.0)
                .unwrap();
            let r = f
                .as_callable()
                .unwrap()
                .call(&JsValue::undefined(), &[], &mut self.0)
                .unwrap();
            self.0.run_jobs().unwrap();
            r.to_number(&mut self.0).unwrap()
        }
    }
}

#[cfg(feature = "quickjs")]
mod imp {
    use rquickjs::{CatchResultExt, Context, Function, Runtime};
    pub const NAME: &str = "quickjs";
    pub struct E(Runtime, Context);
    impl E {
        pub fn new() -> Self {
            let rt = Runtime::new().unwrap();
            let c = Context::full(&rt).unwrap();
            c.with(|c| {
                c.globals()
                    .set("hostAdd", Function::new(c.clone(), |a: f64, b: f64| a + b))
                    .unwrap()
            });
            E(rt, c)
        }
        fn jobs(&self) {
            let _ = self.1.with(|c| c.drain_jobs().map_err(|_| ()));
        }
    }
    impl super::Engine for E {
        fn load(&mut self, code: &str) {
            self.1.with(|c| {
                c.eval::<(), _>(code)
                    .catch(&c)
                    .map_err(|e| e.to_string())
                    .unwrap()
            });
            self.jobs();
        }
        fn call(&mut self, name: &str) -> f64 {
            let r = self.1.with(|c| {
                c.globals()
                    .get::<_, Function>(name)
                    .unwrap()
                    .call::<_, f64>(())
                    .catch(&c)
                    .map_err(|e| e.to_string())
                    .unwrap()
            });
            self.jobs();
            r
        }
    }
}

#[cfg(feature = "v8")]
mod imp {
    pub const NAME: &str = "v8";
    pub struct E(v8::Global<v8::Context>, v8::OwnedIsolate);
    fn add(scope: &mut v8::PinScope, args: v8::FunctionCallbackArguments, mut rv: v8::ReturnValue) {
        let a = args.get(0).number_value(scope).unwrap();
        let b = args.get(1).number_value(scope).unwrap();
        rv.set_double(a + b);
    }
    impl E {
        pub fn new() -> Self {
            v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
            v8::V8::initialize();
            let mut iso = v8::Isolate::new(Default::default());
            let ctx = {
                v8::scope!(let hs, &mut iso);
                let ctx = v8::Context::new(hs, Default::default());
                let scope = &mut v8::ContextScope::new(hs, ctx);
                let f = v8::Function::new(scope, add).unwrap();
                let k = v8::String::new(scope, "hostAdd").unwrap();
                ctx.global(scope).set(scope, k.into(), f.into());
                v8::Global::new(scope, ctx)
            };
            E(ctx, iso)
        }
    }
    impl super::Engine for E {
        fn load(&mut self, code: &str) {
            v8::scope!(let hs, &mut self.1);
            let ctx = v8::Local::new(hs, &self.0);
            let scope = &mut v8::ContextScope::new(hs, ctx);
            let code = v8::String::new(scope, code).unwrap();
            v8::Script::compile(scope, code, None)
                .unwrap()
                .run(scope)
                .unwrap();
        }
        fn call(&mut self, name: &str) -> f64 {
            v8::scope!(let hs, &mut self.1);
            let ctx = v8::Local::new(hs, &self.0);
            let scope = &mut v8::ContextScope::new(hs, ctx);
            let k = v8::String::new(scope, name).unwrap();
            let g = ctx.global(scope);
            let f: v8::Local<v8::Function> = g.get(scope, k.into()).unwrap().try_into().unwrap();
            let r = f.call(scope, g.into(), &[]).unwrap();
            r.number_value(scope).unwrap()
        }
    }
}

fn rss_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    s.lines()
        .find(|l| l.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = std::fs::read_to_string(&args[1]).unwrap();
    let iters: usize = args[2].parse().unwrap();
    let base = rss_kb();
    let t = Instant::now();
    let mut e = imp::E::new();
    let start = t.elapsed();
    let empty = rss_kb();
    let t = Instant::now();
    e.load(&code);
    let load = t.elapsed();
    let mut runs: Vec<(String, Vec<f64>, f64)> =
        args[3..].iter().map(|n| (n.clone(), vec![], 0.0)).collect();
    for _ in 0..iters {
        for (name, times, result) in &mut runs {
            let t = Instant::now();
            *result = e.call(name);
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    let fns: Vec<String> = runs
        .iter_mut()
        .map(|(n, t, r)| {
            t.sort_by(f64::total_cmp);
            format!("\"{n}\":{{\"ms\":{:.3},\"result\":{r}}}", t[t.len() / 2])
        })
        .collect();
    println!(
        "{{\"engine\":\"{}\",\"start_ms\":{:.3},\"load_ms\":{:.3},\"context_kb\":{},\"end_kb\":{},\"fns\":{{{}}}}}",
        imp::NAME,
        start.as_secs_f64() * 1e3,
        load.as_secs_f64() * 1e3,
        empty - base,
        rss_kb() - base,
        fns.join(",")
    );
}
