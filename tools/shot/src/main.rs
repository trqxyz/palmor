//! usage: shot jobs.json
//!
//! `jobs.json` is a list of `{ page, dir, out, width, height, steps }`. For every step
//! `{"shot": "name"}` it writes `out/name.png`; `out/result.json` gets the element positions,
//! the results of the checks and the JavaScript errors. See `tests/visual/run.mjs` for the steps.

use anyrender::{AntiAliasing, PaintScene as _, render_to_buffer};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_test_harness::Harness;
use keyboard_types::{Key, Modifiers, NamedKey};
use kurbo::Rect;
use palmor::{App, PalmorDocument, Value, Window, json};
use serde::Deserialize;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
struct Job {
    /// Path of the HTML file inside `dir`
    page: String,
    dir: String,
    out: String,
    width: u32,
    height: u32,
    steps: Vec<Value>,
    /// The script that lists the positions of all elements
    measure: String,
}

struct Page {
    harness: Harness<PalmorDocument>,
    mouse: (f32, f32),
}

impl Page {
    /// Run the clock for `ms`, in frames of 60 Hz
    fn wait(&mut self, ms: f64) {
        let mut left = ms;
        while left > 0.0 {
            let step = left.min(1000.0 / 60.0);
            self.harness.tick(step / 1000.0);
            left -= step;
        }
        self.idle();
    }

    /// Give worker threads (files, commands) real time to answer, without moving the clock
    fn idle(&mut self) {
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(2));
            self.harness.tick(0.0);
        }
    }

    fn center(&mut self, selector: &str) -> Result<(f32, f32), String> {
        let code = format!(
            "(() => {{ const e = document.querySelector({selector:?}); if (!e) return null; \
             e.scrollIntoViewIfNeeded?.(); const r = e.getBoundingClientRect(); \
             return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
        );
        match self.harness.doc.eval(&code)? {
            Value::Array(p) => Ok((p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32)),
            _ => Err(format!("no element {selector}")),
        }
    }

    fn point(&mut self, value: &Value) -> Result<(f32, f32), String> {
        match value {
            Value::String(selector) => self.center(selector),
            Value::Array(p) => Ok((
                p[0].as_f64().unwrap_or(0.0) as f32,
                p[1].as_f64().unwrap_or(0.0) as f32,
            )),
            _ => Err(format!("bad position {value}")),
        }
    }

    fn move_to(&mut self, (x, y): (f32, f32)) {
        self.mouse = (x, y);
        self.harness.move_mouse_to(x, y);
    }

    fn paint(&mut self, path: &Path, width: u32, height: u32) {
        let mut doc = self.harness.base_mut();
        let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| {
                scene.fill(
                    Default::default(),
                    Default::default(),
                    blitz_dom::util::Color::WHITE,
                    None,
                    &Rect::new(0.0, 0.0, width as f64, height as f64),
                    AntiAliasing::Enabled,
                );
                blitz_paint::paint_scene(scene, &mut doc, 1.0, width, height, 0, 0);
            },
            width,
            height,
        );
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut png = png::Encoder::new(file, width, height);
        png.set_color(png::ColorType::Rgba);
        png.set_compression(png::Compression::Fast);
        png.write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
}

fn key(name: &str) -> (Key, Modifiers) {
    let mut modifiers = Modifiers::empty();
    let mut last = name;
    while let Some((modifier, rest)) = last.split_once('+').filter(|(_, rest)| !rest.is_empty()) {
        modifiers |= match modifier {
            "Shift" => Modifiers::SHIFT,
            "Control" => Modifiers::CONTROL,
            _ => Modifiers::ALT,
        };
        last = rest;
    }
    let key = match last.parse::<NamedKey>() {
        Ok(named) => Key::Named(named),
        Err(_) if last == "Space" => Key::Character(" ".into()),
        Err(_) => Key::Character(last.into()),
    };
    (key, modifiers)
}

fn run(job: &Job) -> Value {
    std::fs::create_dir_all(&job.out).unwrap();
    let app = App::new("dev.palmor.shot")
        .window(Window::new("").size(job.width, job.height))
        .assets(palmor::Assets::folder(job.dir.clone()))
        .index(&job.page);
    let start = Instant::now();
    let mut page = Page {
        harness: Harness::wrap(app.into_document()),
        mouse: (-1.0, -1.0),
    };
    page.harness.pump();
    page.idle();
    let load_ms = start.elapsed().as_secs_f64() * 1000.0;
    // As the reference does, so that work the page put off until the first frames is done
    page.wait(50.0);

    let mut checks = Vec::new();
    let mut rects = serde_json::Map::new();
    let mut failure = None;
    for step in &job.steps {
        let (name, value) = step.as_object().unwrap().iter().next().unwrap();
        let text = value.as_str().unwrap_or_default();
        let result: Result<(), String> = (|| {
            match name.as_str() {
                "wait" => page.wait(value.as_f64().unwrap()),
                "hover" => {
                    let p = page.point(value)?;
                    page.move_to(p);
                }
                "click" => {
                    let p = page.point(value)?;
                    page.move_to(p);
                    page.harness.click_at(p.0, p.1);
                }
                "down" => page.harness.mouse_down_at(page.mouse.0, page.mouse.1),
                "up" => page.harness.mouse_up_at(page.mouse.0, page.mouse.1),
                "type" => text
                    .chars()
                    .for_each(|c| page.harness.type_text(&c.to_string())),
                "press" => {
                    let (key, modifiers) = key(text);
                    page.harness.press_with(key, modifiers);
                }
                "wheel" => {
                    let d = value.as_array().unwrap();
                    let (dx, dy) = (d[0].as_f64().unwrap(), d[1].as_f64().unwrap());
                    // The engine counts in the direction the content moves
                    page.harness.wheel_at(page.mouse.0, page.mouse.1, -dx, -dy);
                }
                "eval" => {
                    page.harness.doc.eval(&format!("{text}; 0"))?;
                }
                "expect" => {
                    let got = page.harness.doc.eval(text);
                    checks.push(match got {
                        Ok(got) => json!({ "code": text, "got": got }),
                        Err(e) => json!({ "code": text, "error": e }),
                    });
                }
                "shot" => {
                    page.harness.tick(0.0);
                    let path = Path::new(&job.out).join(format!("{text}.png"));
                    page.paint(&path, job.width, job.height);
                    rects.insert(text.into(), page.harness.doc.eval(&job.measure)?);
                }
                other => return Err(format!("unknown step {other}")),
            }
            page.idle();
            Ok(())
        })();
        if let Err(e) = result {
            failure = Some(format!("{step}: {e}"));
            break;
        }
    }
    json!({ "load_ms": load_ms, "rects": rects, "checks": checks, "failure": failure,
            "errors": page.harness.doc.take_errors() })
}

/// How long one page may take before it counts as hung
const LIMIT: Duration = Duration::from_secs(60);

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: shot jobs.json");
    let jobs: Vec<Job> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

    if let Some(index) = args.next() {
        let job = &jobs[index.parse::<usize>().unwrap()];
        let result = std::panic::catch_unwind(|| run(job)).unwrap_or_else(|e| {
            let message = e
                .downcast_ref::<String>()
                .cloned()
                .or(e.downcast_ref::<&str>().map(|s| s.to_string()));
            json!({ "failure": format!("panic: {}", message.unwrap_or_default()) })
        });
        let file = Path::new(&job.out).join("result.json");
        std::fs::write(file, serde_json::to_vec(&result).unwrap()).unwrap();
        return;
    }

    // Every page in a process of its own: a crash or an endless loop costs one page, not the run
    let next = AtomicUsize::new(0);
    let program = std::env::current_exe().unwrap();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else { break };
                    let start = Instant::now();
                    let mut child = std::process::Command::new(&program)
                        .args([&path, &index.to_string()])
                        .spawn()
                        .unwrap();
                    let failure = loop {
                        match child.try_wait().unwrap() {
                            Some(status) if status.success() => break None,
                            Some(status) => break Some(format!("the process died: {status}")),
                            None if start.elapsed() > LIMIT => {
                                let _ = child.kill();
                                let _ = child.wait();
                                break Some(format!("hung for {} s", LIMIT.as_secs()));
                            }
                            None => std::thread::sleep(Duration::from_millis(5)),
                        }
                    };
                    if let Some(failure) = failure {
                        let _ = std::fs::create_dir_all(&job.out);
                        let file = Path::new(&job.out).join("result.json");
                        std::fs::write(file, json!({ "failure": failure }).to_string()).unwrap();
                    }
                }
            });
        }
    });
}
