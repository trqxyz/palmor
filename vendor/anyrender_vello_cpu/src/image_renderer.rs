use crate::{ImageCacheConfig, VelloCpuScenePainter};
use anyrender::{ImageRenderer, RenderContext as AnyRenderContext};
use debug_timer::debug_timer;
use std::time::{Duration, Instant};
use vello_cpu::{PixmapMut, ResetOptions};

/// palmor: glyphs are cached once this many frames have followed each other quickly
const FRAMES_BEFORE_CACHING: u32 = 3;
const QUICKLY: Duration = Duration::from_millis(25);

pub struct VelloCpuImageRenderer {
    scene: VelloCpuScenePainter,
    /// The caller's choice of whether glyphs are cached, instead of our own
    glyph_caching: Option<bool>,
    last_frame: Option<Instant>,
    /// How many frames have followed each other quickly
    quick_frames: u32,
}

impl VelloCpuImageRenderer {
    /// Create a renderer with a custom image cache configuration.
    pub fn with_image_cache_config(width: u32, height: u32, config: ImageCacheConfig) -> Self {
        Self::with_scene(VelloCpuScenePainter::with_image_cache_config(
            width as u16,
            height as u16,
            config,
        ))
    }

    fn with_scene(scene: VelloCpuScenePainter) -> Self {
        Self {
            scene,
            glyph_caching: None,
            last_frame: None,
            quick_frames: 0,
        }
    }

    /// Cache glyphs while something is animated or scrolled. A window that is drawn now and
    /// then needs neither the memory nor the time to fill the cache.
    #[cfg(not(target_arch = "wasm32"))]
    fn choose_glyph_caching(&mut self) {
        let now = Instant::now();
        let last = self.last_frame.replace(now);
        self.quick_frames = match last {
            Some(last) if now - last < QUICKLY => self.quick_frames.saturating_add(1),
            _ => 0,
        };
        let enabled = self.quick_frames >= FRAMES_BEFORE_CACHING;
        self.scene
            .set_glyph_caching(self.glyph_caching.unwrap_or(enabled));
    }

    /// Enable or disable caching of rasterized glyphs in Vello's glyph atlas.
    ///
    /// By default they are cached while something is animated or scrolled.
    ///
    /// Note: Vello considers atlas-backed glyph caching experimental.
    pub fn set_glyph_caching(&mut self, enabled: bool) {
        self.glyph_caching = Some(enabled);
        self.scene.set_glyph_caching(enabled);
    }

    /// Drop all cached image conversions.
    pub fn clear_image_cache(&mut self) {
        self.scene.clear_image_cache();
    }
}

impl AnyRenderContext for VelloCpuImageRenderer {}
impl ImageRenderer for VelloCpuImageRenderer {
    type ScenePainter<'a> = VelloCpuScenePainter;

    fn new(width: u32, height: u32) -> Self {
        Self::with_scene(VelloCpuScenePainter::new(width as u16, height as u16))
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.scene.render_ctx.reset_with(ResetOptions {
            size: Some((width as u16, height as u16)),
            ..Default::default()
        });
    }

    fn reset(&mut self) {
        self.scene.render_ctx.reset();
    }

    fn render<F: FnOnce(&mut Self::ScenePainter<'_>)>(&mut self, draw_fn: F, buffer: &mut [u8]) {
        debug_timer!(timer, feature = "log_frame_times");

        #[cfg(not(target_arch = "wasm32"))]
        self.choose_glyph_caching();
        draw_fn(&mut self.scene);
        timer.record_time("cmds");

        self.scene.render_ctx.flush();
        timer.record_time("flush");

        self.scene.render_ctx.render(
            PixmapMut::new(
                self.scene.render_ctx.width(),
                self.scene.render_ctx.height(),
                buffer,
            )
            .unwrap(),
            &mut self.scene.resources,
        );
        timer.record_time("render");

        self.scene.maintain();
        timer.record_time("maintain");

        timer.print_times("vello_cpu: ");
    }

    fn render_to_vec<F: FnOnce(&mut Self::ScenePainter<'_>)>(
        &mut self,
        draw_fn: F,
        buffer: &mut Vec<u8>,
    ) {
        let width = self.scene.render_ctx.width();
        let height = self.scene.render_ctx.height();
        buffer.resize(width as usize * height as usize * 4, 0);
        self.render(draw_fn, buffer);
    }
}
