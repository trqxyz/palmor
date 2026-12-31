//! The drawing context of `<canvas>`, on the CPU.
//!
//! Drawing collects a scene. It becomes pixels when somebody looks: when the window is painted,
//! or when the page reads the pixels.

mod ops;
mod path;
mod text;

pub use ops::{Ops, numbers_from, path_from};
pub use path::Path;
pub use text::{Align, Baseline, Font, Metrics, Text, TextContext};
pub use vello_cpu::Pixmap;
pub use vello_cpu::color::{AlphaColor, Srgb};
pub use vello_cpu::kurbo;
pub use vello_cpu::peniko;

use kurbo::{Affine, BezPath, Rect, Shape, Stroke, Vec2};
use peniko::{BlendMode, Compose, Extend, Fill, Gradient, ImageQuality, ImageSampler, Mix};
use std::sync::Arc;
use vello_cpu::color::PremulRgba8;
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::{
    Image, ImageSource, PaintType, RasterizerSettings, RenderContext, Resources, TargetInit,
};

pub type Color = AlphaColor<Srgb>;

/// Larger canvases stay empty, as in browsers
pub const MAX_SIZE: u32 = 16384;
/// Turn the scene into pixels before it takes too much memory
const MAX_SCENE: usize = 20_000;

/// What shapes are filled with
#[derive(Clone, Debug)]
pub enum Paint {
    Color(Color),
    Gradient(Arc<Gradient>),
    Pattern(Arc<Pattern>),
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub image: Arc<Pixmap>,
    pub repeat_x: bool,
    pub repeat_y: bool,
    pub transform: Affine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub blur: f32,
    pub offset: Vec2,
}

impl Shadow {
    fn is_visible(&self) -> bool {
        self.color.components[3] > 0.0 && (self.blur > 0.0 || self.offset != Vec2::ZERO)
    }
}

/// Everything that `save` keeps
#[derive(Clone, Debug)]
pub struct State {
    pub transform: Affine,
    pub fill: Paint,
    pub stroke: Paint,
    pub line: Stroke,
    pub alpha: f32,
    pub blend: BlendMode,
    pub shadow: Shadow,
    pub smooth: bool,
    pub font: Font,
    pub align: Align,
    pub baseline: Baseline,
    pub rtl: bool,
    clips: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            transform: Affine::IDENTITY,
            fill: Paint::Color(Color::BLACK),
            stroke: Paint::Color(Color::BLACK),
            line: Stroke::new(1.0)
                .with_caps(kurbo::Cap::Butt)
                .with_join(kurbo::Join::Miter)
                .with_miter_limit(10.0),
            alpha: 1.0,
            blend: BlendMode::default(),
            shadow: Shadow {
                color: Color::TRANSPARENT,
                blur: 0.0,
                offset: Vec2::ZERO,
            },
            smooth: true,
            font: Font::default(),
            align: Align::Start,
            baseline: Baseline::Alphabetic,
            rtl: false,
            clips: 0,
        }
    }
}

/// Where the content below the scene is
#[derive(Clone, Copy, PartialEq)]
enum Below {
    /// In the pixels: the scene goes on top
    Pixels,
    /// In the scene itself, which replaces the pixels
    Scene,
}

pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Pixmap,
    scene: RenderContext,
    resources: Resources,
    below: Below,
    /// Shapes in the scene
    count: usize,
    pub state: State,
    saved: Vec<State>,
    /// In pixels, not affected by the transform
    pub path: Path,
    clips: Vec<(BezPath, Fill)>,
    /// Goes up with every change
    version: u64,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let fits = |size: u32| if size > MAX_SIZE { 0 } else { size };
        // The scene needs at least one pixel
        let size = |size: u32| fits(size).max(1) as u16;
        let (w, h) = (size(width), size(height));
        Self {
            width,
            height,
            pixels: Pixmap::new(w, h),
            scene: RenderContext::new(w, h),
            resources: Resources::new(),
            below: Below::Pixels,
            count: 0,
            state: State::default(),
            saved: Vec::new(),
            path: Path::default(),
            clips: Vec::new(),
            version: 0,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn version(&self) -> u64 {
        self.version
    }

    fn area(&self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            f64::from(self.pixels.width()),
            f64::from(self.pixels.height()),
        )
    }

    // ---- State ----

    /// Everything as at the start, but the pixels stay
    pub fn reset_state(&mut self) {
        self.flush();
        self.pop_clips();
        self.clips.clear();
        self.saved.clear();
        self.state = State::default();
        self.path.clear();
    }

    pub fn save(&mut self) {
        self.saved.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            while self.clips.len() > state.clips {
                self.scene.pop_clip();
                self.clips.pop();
            }
            self.state = state;
        }
    }

    pub fn clip(&mut self, path: &BezPath, rule: Fill) {
        self.push_clip(path, rule);
        self.clips.push((path.clone(), rule));
        self.state.clips = self.clips.len();
    }

    fn push_clip(&mut self, path: &BezPath, rule: Fill) {
        self.scene.set_transform(Affine::IDENTITY);
        self.scene.set_fill_rule(rule);
        self.scene.push_clip_path(path);
    }

    // ---- Shapes ----

    pub fn fill(&mut self, path: &BezPath, rule: Fill) {
        let paint = self.state.fill.clone();
        self.draw(&paint, Affine::IDENTITY, |scene, _| {
            scene.set_fill_rule(rule);
            scene.fill_path(path);
        });
    }

    pub fn stroke(&mut self, path: &BezPath) {
        // The line is as wide as the transform makes it, so the path goes back first
        let transform = self.state.transform;
        if transform.determinant().abs() < 1e-12 {
            return;
        }
        let path = transform.inverse() * path.clone();
        let (paint, line) = (self.state.stroke.clone(), self.state.line.clone());
        self.draw(&paint, transform, |scene, _| {
            scene.set_stroke(line.clone());
            scene.stroke_path(&path);
        });
    }

    pub fn fill_rect(&mut self, rect: Rect) {
        let paint = self.state.fill.clone();
        let opaque = matches!(&paint, Paint::Color(c) if c.components[3] * self.state.alpha >= 1.0);
        if opaque && self.state.blend == BlendMode::default() && self.covers_all(rect) {
            // Nothing below will be seen
            self.forget();
        }
        self.draw(&paint, self.state.transform, |scene, _| {
            scene.set_fill_rule(Fill::NonZero);
            scene.fill_rect(&rect);
        });
    }

    pub fn stroke_rect(&mut self, rect: Rect) {
        let (paint, line) = (self.state.stroke.clone(), self.state.line.clone());
        self.draw(&paint, self.state.transform, |scene, _| {
            scene.set_stroke(line.clone());
            scene.stroke_rect(&rect);
        });
    }

    pub fn clear_rect(&mut self, rect: Rect) {
        if self.covers_all(rect) {
            self.forget();
            return;
        }
        let kept = self.state.clone();
        self.state.alpha = 1.0;
        self.state.shadow.color = Color::TRANSPARENT;
        self.state.blend = BlendMode::new(Mix::Normal, Compose::DestOut);
        self.draw(
            &Paint::Color(Color::BLACK),
            self.state.transform,
            |scene, _| {
                scene.set_fill_rule(Fill::NonZero);
                scene.fill_rect(&rect);
            },
        );
        self.state = kept;
    }

    /// Draw a part of an image into a rectangle
    pub fn draw_image(&mut self, image: &Arc<Pixmap>, from: Rect, to: Rect) {
        let whole = Rect::new(0.0, 0.0, image.width().into(), image.height().into());
        // Parts outside of the image are transparent, so the target shrinks along
        let (from, to) = (from.abs(), to.abs());
        let visible = from.intersect(whole);
        if visible.is_zero_area() || from.is_zero_area() || to.is_zero_area() {
            return;
        }
        let scale = Vec2::new(to.width() / from.width(), to.height() / from.height());
        let place = Affine::translate(to.origin().to_vec2())
            * Affine::scale_non_uniform(scale.x, scale.y)
            * Affine::translate(-from.origin().to_vec2());
        let to = place.transform_rect_bbox(visible);
        // Smoothing would mix in the pixels next to the part
        let (image, place) = match visible == whole {
            true => (image.clone(), place),
            false => {
                let around = visible.expand();
                let part = crop(image, around);
                (
                    Arc::new(part),
                    place * Affine::translate(around.origin().to_vec2()),
                )
            }
        };
        let paint = Paint::Pattern(Arc::new(Pattern {
            image,
            repeat_x: false,
            repeat_y: false,
            transform: place,
        }));
        self.draw(&paint, self.state.transform, |scene, _| {
            scene.set_fill_rule(Fill::NonZero);
            scene.fill_rect(&to);
        });
    }

    /// Draw text that [`TextContext::layout`] has prepared
    pub fn draw_text(&mut self, text: &Text, x: f64, y: f64, max_width: Option<f64>, line: bool) {
        let metrics = text.metrics();
        let width = f64::from(metrics.width);
        let squeeze = max_width.map_or(1.0, |max| (max / width).min(1.0));
        if squeeze <= 0.0 || squeeze.is_nan() {
            return;
        }
        let x = x - f64::from(self.state.align.share(self.state.rtl)) * width * squeeze;
        let y = y + f64::from(self.state.baseline.offset(&metrics));
        let transform = self.state.transform
            * Affine::translate((x, y))
            * Affine::scale_non_uniform(squeeze, 1.0);
        let state = &self.state;
        let paint = if line { &state.stroke } else { &state.fill }.clone();
        let stroke = line.then(|| state.line.clone());
        self.draw(&paint, transform, |scene, resources| {
            text.draw(scene, resources, stroke.as_ref());
        });
    }

    // ---- Pixels ----

    /// The canvas as it is now
    pub fn pixels(&mut self) -> &Pixmap {
        self.flush();
        &self.pixels
    }

    /// A part of the canvas as RGBA without premultiplied alpha. Outside of it is transparent.
    pub fn read(&mut self, x: i32, y: i32, width: u32, height: u32) -> Vec<u8> {
        self.flush();
        let mut out = vec![0; width as usize * height as usize * 4];
        self.rows(x, y, width, height, |pixels, row, column, count, at| {
            let from = &pixels.data()[row..row + count];
            for (to, from) in out[column..].as_chunks_mut::<4>().0.iter_mut().zip(from) {
                to.copy_from_slice(&plain(*from));
            }
            let _ = at;
        });
        out
    }

    /// Replace pixels. `data` is `width` pixels wide; only the part `(x, y, w, h)` of it is used.
    pub fn write(&mut self, data: &[u8], width: u32, at: (i32, i32), part: (u32, u32, u32, u32)) {
        self.flush();
        let (px, py, w, h) = part;
        let (x, y) = (
            at.0.saturating_add(px as i32),
            at.1.saturating_add(py as i32),
        );
        let (w, h) = (w.min(width.saturating_sub(px)), h);
        self.rows(x, y, w, h, |pixels, row, column, count, _| {
            // `column` counts bytes in a picture that is `w` wide
            let (line, inside) = (column / 4 / w as usize, column / 4 % w as usize);
            let start = ((py as usize + line) * width as usize + px as usize + inside) * 4;
            let Some(from) = data.get(start..start + count * 4) else {
                return;
            };
            let to = &mut pixels.data_mut()[row..row + count];
            for (to, from) in to.iter_mut().zip(from.as_chunks::<4>().0) {
                *to = premultiplied(*from);
            }
        });
        self.pixels.set_may_have_transparency(true);
        self.version += 1;
    }

    /// Visit the rows of a part that are inside of the canvas: the first pixel, the first byte
    /// in the part, and the number of pixels
    fn rows(
        &mut self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        mut f: impl FnMut(&mut Pixmap, usize, usize, usize, usize),
    ) {
        let (w, h) = (
            i64::from(self.pixels.width()),
            i64::from(self.pixels.height()),
        );
        let (x, y) = (i64::from(x), i64::from(y));
        let (left, right) = (x.max(0), (x + i64::from(width)).min(w));
        if left >= right {
            return;
        }
        for row in y.max(0)..(y + i64::from(height)).min(h) {
            let first = (row * w + left) as usize;
            let inside = ((row - y) * i64::from(width) + left - x) as usize * 4;
            f(
                &mut self.pixels,
                first,
                inside,
                (right - left) as usize,
                row as usize,
            );
        }
    }

    // ---- The scene ----

    fn covers_all(&self, rect: Rect) -> bool {
        let c = self.state.transform.as_coeffs();
        self.clips.is_empty() && !self.state.shadow.is_visible() && c[1] == 0.0 && c[2] == 0.0 && {
            let rect = self.state.transform.transform_rect_bbox(rect);
            rect.contains_rect(self.area())
        }
    }

    /// Start again with an empty canvas
    fn forget(&mut self) {
        self.scene.reset();
        self.below = Below::Scene;
        self.count = 0;
        self.version += 1;
    }

    /// Draw one shape. `place` transforms the shape, the paint always follows the state.
    fn draw(
        &mut self,
        paint: &Paint,
        place: Affine,
        shape: impl Fn(&mut RenderContext, &mut Resources),
    ) {
        if self.state.alpha <= 0.0 || !place.is_finite() || place.determinant() == 0.0 {
            return;
        }
        let blend = self.state.blend;
        if blend != BlendMode::default() {
            self.take_below();
        }
        let Some((brush, brush_place, band)) = self.brush(paint) else {
            return;
        };
        self.count += 1;
        self.version += 1;

        // These also change what the shape does not cover
        let everywhere = matches!(
            blend.compose,
            Compose::Copy
                | Compose::Clear
                | Compose::SrcIn
                | Compose::SrcOut
                | Compose::DestIn
                | Compose::DestAtop
        );
        let shadow = self.state.shadow;
        let user = self.state.transform;
        let area = self.area().to_path(0.1);
        let scene = &mut self.scene;
        let resources = &mut self.resources;
        let mut paint = |scene: &mut RenderContext| {
            if let Some(band) = &band {
                scene.set_transform(user);
                scene.set_fill_rule(Fill::NonZero);
                scene.push_clip_path(&band.to_path(0.1));
            }
            scene.set_transform(place);
            scene.set_paint(brush.clone());
            scene.set_paint_transform(place.inverse() * user * brush_place);
            shape(scene, resources);
            scene.reset_paint_transform();
            if band.is_some() {
                scene.pop_clip();
            }
        };
        if shadow.is_visible() {
            scene.set_transform(Affine::IDENTITY);
            scene.set_blend_mode(BlendMode::default());
            let filter = Filter::from_primitive(FilterPrimitive::DropShadowOnly {
                dx: shadow.offset.x as f32,
                dy: shadow.offset.y as f32,
                std_deviation: shadow.blur / 2.0,
                color: shadow.color,
                edge_mode: EdgeMode::None,
            });
            scene.push_layer(None, Some(blend), None, None, Some(filter));
            paint(scene);
            scene.pop_layer();
        }
        if everywhere {
            scene.set_transform(Affine::IDENTITY);
            scene.set_blend_mode(BlendMode::default());
            scene.set_fill_rule(Fill::NonZero);
            scene.push_layer(Some(&area), Some(blend), None, None, None);
            paint(scene);
            scene.pop_layer();
        } else {
            scene.set_blend_mode(blend);
            paint(scene);
            scene.set_blend_mode(BlendMode::default());
        }
        if self.count >= MAX_SCENE {
            self.flush();
        }
    }

    /// The paint, its transform in user space, and the part of user space that it covers
    fn brush(&self, paint: &Paint) -> Option<(PaintType, Affine, Option<Rect>)> {
        const FAR: f64 = 1e6;
        let alpha = self.state.alpha;
        Some(match paint {
            Paint::Color(color) => (color.multiply_alpha(alpha).into(), Affine::IDENTITY, None),
            Paint::Gradient(gradient) => {
                if gradient.stops.is_empty() {
                    return None;
                }
                let gradient = match alpha < 1.0 {
                    true => (**gradient).clone().multiply_alpha(alpha),
                    false => (**gradient).clone(),
                };
                (gradient.into(), Affine::IDENTITY, None)
            }
            Paint::Pattern(pattern) => {
                let extend = |repeat| if repeat { Extend::Repeat } else { Extend::Pad };
                let image = Image {
                    image: ImageSource::Pixmap(pattern.image.clone()),
                    sampler: ImageSampler {
                        x_extend: extend(pattern.repeat_x),
                        y_extend: extend(pattern.repeat_y),
                        quality: match self.state.smooth {
                            true => ImageQuality::Medium,
                            false => ImageQuality::Low,
                        },
                        alpha,
                    },
                };
                let size = |repeat: bool, size: u16| match repeat {
                    true => (-FAR, FAR),
                    false => (0.0, f64::from(size)),
                };
                let (x0, x1) = size(pattern.repeat_x, pattern.image.width());
                let (y0, y1) = size(pattern.repeat_y, pattern.image.height());
                let c = pattern.transform.as_coeffs();
                // `draw_image` has the right shape already
                let band =
                    (!pattern.repeat_x || !pattern.repeat_y) && c == [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                (
                    image.into(),
                    pattern.transform,
                    band.then_some(Rect::new(x0, y0, x1, y1)),
                )
            }
        })
    }

    /// Bring the pixels into the scene, so that shapes can mix with them
    fn take_below(&mut self) {
        if self.below == Below::Scene {
            return;
        }
        self.flush();
        self.pop_clips();
        let empty = Pixmap::new(self.pixels.width(), self.pixels.height());
        let pixels = std::mem::replace(&mut self.pixels, empty);
        let image = Image {
            image: ImageSource::Pixmap(Arc::new(pixels)),
            sampler: ImageSampler::new().with_quality(ImageQuality::Low),
        };
        let area = self.area();
        self.scene.set_transform(Affine::IDENTITY);
        self.scene.set_blend_mode(BlendMode::default());
        self.scene.set_paint(image);
        self.scene.fill_rect(&area);
        self.below = Below::Scene;
        self.push_clips();
    }

    fn pop_clips(&mut self) {
        for _ in 0..self.clips.len() {
            self.scene.pop_clip();
        }
    }

    fn push_clips(&mut self) {
        let clips = std::mem::take(&mut self.clips);
        for (path, rule) in &clips {
            self.push_clip(path, *rule);
        }
        self.clips = clips;
    }

    /// Turn the scene into pixels
    fn flush(&mut self) {
        if self.count == 0 && self.below == Below::Pixels {
            return;
        }
        self.pop_clips();
        self.scene.flush();
        let settings = RasterizerSettings {
            target_init: match self.below {
                Below::Pixels => TargetInit::SrcOver,
                Below::Scene => TargetInit::Clear(Color::TRANSPARENT),
            },
            ..Default::default()
        };
        self.scene
            .render_with(&mut self.pixels, &mut self.resources, settings);
        self.pixels.set_may_have_transparency(true);
        self.scene.reset();
        self.below = Below::Pixels;
        self.count = 0;
        self.push_clips();
    }
}

/// A copy of a part of an image. `part` has whole numbers and is inside of the image.
fn crop(image: &Pixmap, part: Rect) -> Pixmap {
    let (x, y) = (part.x0 as usize, part.y0 as usize);
    let (width, height) = (part.width() as usize, part.height() as usize);
    let stride = usize::from(image.width());
    let mut out = Pixmap::new(width as u16, height as u16);
    for (row, to) in out.data_mut().chunks_exact_mut(width).enumerate() {
        let start = (y + row) * stride + x;
        to.copy_from_slice(&image.data()[start..start + width]);
    }
    out.set_may_have_transparency(image.may_have_transparency());
    out
}

fn plain(p: PremulRgba8) -> [u8; 4] {
    let a = u32::from(p.a);
    if a == 0 {
        return [0; 4];
    }
    let part = |c: u8| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8;
    [part(p.r), part(p.g), part(p.b), p.a]
}

fn premultiplied([r, g, b, a]: [u8; 4]) -> PremulRgba8 {
    let part = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
    PremulRgba8 {
        r: part(r),
        g: part(g),
        b: part(b),
        a,
    }
}

/// An image from RGBA pixels without premultiplied alpha
pub fn image(width: u32, height: u32, rgba: &[u8]) -> Option<Arc<Pixmap>> {
    let (w, h) = (u16::try_from(width).ok()?, u16::try_from(height).ok()?);
    let mut out = Pixmap::new(w, h);
    if w == 0 || h == 0 || rgba.len() < out.data().len() * 4 {
        return None;
    }
    let mut transparent = false;
    for (to, from) in out.data_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
        *to = premultiplied(*from);
        transparent |= from[3] != 255;
    }
    out.set_may_have_transparency(transparent);
    Some(Arc::new(out))
}

/// RGBA pixels without premultiplied alpha
pub fn plain_pixels(image: &Pixmap) -> Vec<u8> {
    image.data().iter().flat_map(|p| plain(*p)).collect()
}

/// The picture as a PNG file. `rgba` has no premultiplied alpha.
pub fn png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(rgba).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// What `globalCompositeOperation` calls the ways to mix colours
pub fn blend_mode(name: &str) -> Option<BlendMode> {
    let compose = |compose| BlendMode::new(Mix::Normal, compose);
    let mix = |mix| BlendMode::new(mix, Compose::SrcOver);
    Some(match name {
        "source-over" => BlendMode::default(),
        "source-in" => compose(Compose::SrcIn),
        "source-out" => compose(Compose::SrcOut),
        "source-atop" => compose(Compose::SrcAtop),
        "destination-over" => compose(Compose::DestOver),
        "destination-in" => compose(Compose::DestIn),
        "destination-out" => compose(Compose::DestOut),
        "destination-atop" => compose(Compose::DestAtop),
        "lighter" => compose(Compose::Plus),
        "copy" => compose(Compose::Copy),
        "xor" => compose(Compose::Xor),
        "multiply" => mix(Mix::Multiply),
        "screen" => mix(Mix::Screen),
        "overlay" => mix(Mix::Overlay),
        "darken" => mix(Mix::Darken),
        "lighten" => mix(Mix::Lighten),
        "color-dodge" => mix(Mix::ColorDodge),
        "color-burn" => mix(Mix::ColorBurn),
        "hard-light" => mix(Mix::HardLight),
        "soft-light" => mix(Mix::SoftLight),
        "difference" => mix(Mix::Difference),
        "exclusion" => mix(Mix::Exclusion),
        "hue" => mix(Mix::Hue),
        "saturation" => mix(Mix::Saturation),
        "color" => mix(Mix::Color),
        "luminosity" => mix(Mix::Luminosity),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
