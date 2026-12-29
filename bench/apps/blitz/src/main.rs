//! Baseline: open an HTML file in a window with unmodified upstream Blitz.
//! With `BENCH_FRAMES=<path>` the duration of every redraw is written there on exit.

use blitz_dom::DocumentConfig;
use blitz_shell::{BlitzApplication, BlitzShellProxy, WindowConfig, create_default_event_loop};
use std::time::Instant;
use winit_core::application::ApplicationHandler;
use winit_core::event::WindowEvent;
use winit_core::event_loop::ActiveEventLoop;
use winit_core::window::{WindowAttributes, WindowId};

#[cfg(feature = "skia")]
use anyrender_skia::SkiaWindowRenderer as Renderer;
#[cfg(any(feature = "skia-pixels", feature = "skia-softbuffer"))]
use anyrender_skia::raster::SkiaRasterWindowRenderer as Renderer;
#[cfg(feature = "vello")]
use anyrender_vello::VelloWindowRenderer as Renderer;
#[cfg(any(feature = "vello-cpu-pixels", feature = "vello-cpu-softbuffer"))]
use anyrender_vello_cpu::VelloCpuWindowRenderer as Renderer;
#[cfg(feature = "vello-gpu")]
use anyrender_vello_gpu::VelloGpuWindowRenderer as Renderer;

struct Timed {
    app: BlitzApplication<Renderer>,
    frames: Vec<u64>,
    out: Option<String>,
}

impl Timed {
    fn flush(&self) {
        if let Some(path) = &self.out {
            let text: Vec<String> = self.frames.iter().map(u64::to_string).collect();
            let _ = std::fs::write(path, text.join("\n"));
        }
    }
}

impl ApplicationHandler for Timed {
    fn can_create_surfaces(&mut self, el: &dyn ActiveEventLoop) {
        self.app.can_create_surfaces(el)
    }
    fn destroy_surfaces(&mut self, el: &dyn ActiveEventLoop) {
        self.app.destroy_surfaces(el)
    }
    fn window_event(&mut self, el: &dyn ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        let start = Instant::now();
        self.app.window_event(el, id, event);
        if redraw && self.out.is_some() {
            self.frames.push(start.elapsed().as_micros() as u64);
            if self.frames.len() % 30 == 0 {
                self.flush();
            }
        }
    }
    fn proxy_wake_up(&mut self, el: &dyn ActiveEventLoop) {
        self.app.proxy_wake_up(el)
    }
    fn about_to_wait(&mut self, el: &dyn ActiveEventLoop) {
        self.app.about_to_wait(el)
    }
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: blitz-base <file.html>");
    let path = std::fs::canonicalize(path).unwrap();
    let html = std::fs::read_to_string(&path).unwrap();
    let config = DocumentConfig {
        base_url: Some(format!("file://{}", path.display())),
        ..Default::default()
    };

    let event_loop = create_default_event_loop();
    let (proxy, receiver) = BlitzShellProxy::new(event_loop.create_proxy());

    #[cfg(feature = "js")]
    let doc = {
        let mut doc = blitz_vibey_script::ScriptDocument::from_html(&html, config);
        doc.execute_scripts();
        doc
    };
    #[cfg(not(feature = "js"))]
    let doc = blitz_html::HtmlDocument::from_html(&html, config);

    let attributes = WindowAttributes::default().with_surface_size(dpi::LogicalSize::new(800, 600));
    let window = WindowConfig::with_attributes(Box::new(doc) as _, Renderer::new(), attributes);
    let mut app = BlitzApplication::new(proxy, receiver);
    app.add_window(window);
    event_loop
        .run_app(Box::new(Timed {
            app,
            frames: Vec::new(),
            out: std::env::var("BENCH_FRAMES").ok(),
        }))
        .unwrap();
}
