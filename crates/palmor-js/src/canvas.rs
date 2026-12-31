//! The canvases of a page: `canvas.js` sends lists of operations, the window shows the pixels.

use crate::natives::{Id, OrNull, natives};
use crate::runtime::Shared;
use crate::value::buffer_bytes;
use blitz_dom::node::{ImageData, RasterImageData};
use blitz_dom::{BaseDocument, NodeId, local_name};
use linebender_resource_handle::WeakBlob;
use palmor_canvas::kurbo::{BezPath, Point, Shape as _, Stroke, StrokeOpts, stroke};
use palmor_canvas::{Canvas, Ops, Pixmap, TextContext, numbers_from, path_from};
use rquickjs::convert::List;
use rquickjs::{ArrayBuffer, Ctx, Function, Object, Result};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

struct Entry {
    canvas: Canvas,
    /// The version that the page shows
    shown: Option<u64>,
    /// The last copy for `drawImage`, and the version it shows
    copy: Option<(u64, Arc<Pixmap>)>,
}

#[derive(Default)]
pub(crate) struct Canvases {
    entries: HashMap<NodeId, Entry>,
    /// The images that the next list of operations refers to
    images: Vec<Arc<Pixmap>>,
    long_path: Vec<f64>,
    patterns: HashMap<u32, Arc<Pixmap>>,
    next_pattern: u32,
    /// Decoded `<img>` elements by the number of their data. Removed with the image.
    decoded: HashMap<u64, (WeakBlob<u8>, Arc<Pixmap>)>,
    text: TextContext,
}

/// The `width` and `height` attributes
fn size(doc: &BaseDocument, id: NodeId) -> Option<(u32, u32)> {
    let element = doc.get_node(id)?.element_data()?;
    if element.name.local != local_name!("canvas") {
        return None;
    }
    let read = |name, start| {
        let text = element.attr(name).unwrap_or("").trim_start();
        let text = text.strip_prefix('+').unwrap_or(text);
        let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        text[..digits].parse().unwrap_or(start)
    };
    let size = (
        read(local_name!("width"), 300),
        read(local_name!("height"), 150),
    );
    Some(size)
}

impl Canvases {
    fn get(&mut self, doc: &BaseDocument, id: NodeId) -> Option<&mut Entry> {
        let size = size(doc, id)?;
        let new = || Entry {
            canvas: Canvas::new(size.0, size.1),
            shown: None,
            copy: None,
        };
        let entry = self.entries.entry(id).or_insert_with(new);
        if (entry.canvas.width(), entry.canvas.height()) != size {
            *entry = new();
        }
        Some(entry)
    }

    /// The pixels of an `<img>` or `<canvas>`
    fn picture(&mut self, doc: &BaseDocument, id: NodeId) -> Option<Arc<Pixmap>> {
        if size(doc, id).is_some() {
            let entry = self.get(doc, id)?;
            let version = entry.canvas.version();
            if entry.copy.as_ref().is_none_or(|(seen, _)| *seen != version) {
                entry.copy = Some((version, Arc::new(entry.canvas.pixels().clone())));
            }
            return entry.copy.as_ref().map(|(_, copy)| copy.clone());
        }
        let ImageData::Raster(image) = doc.get_node(id)?.element_data()?.image_data()? else {
            return None;
        };
        if let Some((_, known)) = self.decoded.get(&image.data.id()) {
            return Some(known.clone());
        }
        self.decoded
            .retain(|_, (source, _)| source.upgrade().is_some());
        let pixels = palmor_canvas::image(image.width, image.height, image.data.data())?;
        let entry = (image.data.downgrade(), pixels.clone());
        self.decoded.insert(image.data.id(), entry);
        Some(pixels)
    }

    /// Hand the pixels that changed to the page
    pub fn show(&mut self, doc: &mut BaseDocument) {
        // The nodes of these canvases are gone
        self.entries.retain(|id, _| doc.get_node(*id).is_some());
        for (id, entry) in &mut self.entries {
            let version = entry.canvas.version();
            if entry.shown == Some(version) || entry.canvas.width() == 0 {
                continue;
            }
            if !doc.get_node(*id).is_some_and(|n| n.flags.is_in_document()) {
                continue;
            }
            entry.shown = Some(version);
            let (width, height) = (entry.canvas.width(), entry.canvas.height());
            let pixels = entry.canvas.pixels().data_as_u8_slice().to_vec();
            let mut image = RasterImageData::new(width, height, Arc::new(pixels));
            image.premultiplied = true;
            doc.set_element_pixels(*id, image);
        }
    }

    /// Take over the picture of a WebGL canvas, for `drawImage` and the like
    #[cfg(feature = "webgl")]
    fn take_picture(
        &mut self,
        doc: &BaseDocument,
        id: NodeId,
        (w, h, mut rgba): (u32, u32, Vec<u8>),
    ) {
        for p in rgba.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        if let Some(entry) = self.get(doc, id) {
            entry.canvas.write(&rgba, w, (0, 0), (0, 0, w, h));
            // The page already shows what WebGL has drawn
            entry.shown = Some(entry.canvas.version());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn floats(data: &ArrayBuffer, count: usize) -> Vec<f64> {
    let bytes = buffer_bytes(data);
    let numbers = bytes.as_chunks::<8>().0.iter().take(count);
    numbers.map(|b| f64::from_ne_bytes(*b)).collect()
}

pub(crate) fn table<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>, t: &Object<'js>) -> Result<()> {
    natives! { t, ctx, shared;
        canvasChanged = |s| s.doc.borrow().shell_provider.request_redraw();
        canvasStart = |s, id: Id| {
            if let Some(entry) = s.canvases.borrow_mut().get(&s.doc.borrow(), id.0) {
                entry.canvas.reset_state();
            }
        };
        canvasReset = |s, id: Id| {
            let mut all = s.canvases.borrow_mut();
            all.entries.remove(&id.0);
            all.get(&s.doc.borrow(), id.0);
        };
        canvasDraw = |s, id: Id, data: ArrayBuffer<'_>, count: usize, texts: Vec<String>| {
            let numbers = floats(&data, count);
            let doc = s.doc.borrow();
            let mut all = s.canvases.borrow_mut();
            let all = &mut *all;
            let images = std::mem::take(&mut all.images);
            let long_path = std::mem::take(&mut all.long_path);
            if all.get(&doc, id.0).is_none() {
                return;
            }
            let Some(entry) = all.entries.get_mut(&id.0) else { return };
            let text = &mut all.text;
            let mut fonts = None;
            entry.canvas.run(&mut Ops {
                numbers: &numbers,
                texts: &texts,
                images: &images,
                pattern: &|id| all.patterns.get(&id).cloned(),
                layout: &mut |line, font| {
                    let fonts = fonts.get_or_insert_with(|| doc.font_ctx.lock().unwrap());
                    text.layout(fonts, line, font)
                },
                long_path: (!long_path.is_empty()).then_some(&long_path),
            });
        };
        canvasPath = |s, id: Id, path: Vec<f64>| { s.canvases.borrow_mut().long_path = path; };
        canvasImage = |s, id: Id| as List<(i32, u32, u32)> => {
            let mut all = s.canvases.borrow_mut();
            let Some(image) = all.picture(&s.doc.borrow(), id.0) else { return List((-1, 0, 0)) };
            let size = (u32::from(image.width()), u32::from(image.height()));
            all.images.push(image);
            List((all.images.len() as i32 - 1, size.0, size.1))
        };
        canvasPattern = |s, id: Id| {
            let mut all = s.canvases.borrow_mut();
            let Some(image) = all.picture(&s.doc.borrow(), id.0) else { return -1.0 };
            all.next_pattern += 1;
            let number = all.next_pattern;
            all.patterns.insert(number, image);
            f64::from(number)
        };
        canvasForget = |s, id: u32| { s.canvases.borrow_mut().patterns.remove(&id); };
        canvasBlend = |s, name: String| palmor_canvas::blend_mode(&name).is_some();
        canvasMeasure = |s, id: Id, line: String| as Vec<f32> => {
            let doc = s.doc.borrow();
            let mut all = s.canvases.borrow_mut();
            let Some(state) = all.get(&doc, id.0).map(|e| e.canvas.state.clone()) else { return vec![0.0; 9] };
            let text = all.text.layout(&mut doc.font_ctx.lock().unwrap(), &line, &state.font);
            let metrics = text.metrics();
            let [left, top, right, bottom] = text.ink();
            let x = state.align.share(state.rtl) * metrics.width;
            let y = state.baseline.offset(&metrics);
            vec![
                metrics.width, -top - y, bottom + y, x - left, right - x,
                metrics.ascent - y, metrics.descent + y, metrics.ascent * 0.8 - y, -y,
            ]
        };
        canvasHit = |s, id: Id, path: Option<Vec<f64>>, x: f64, y: f64, even_odd: bool, line: bool| {
            let mut all = s.canvases.borrow_mut();
            let Some(entry) = all.get(&s.doc.borrow(), id.0) else { return false };
            let state = &entry.canvas.state;
            let path = match path {
                Some(path) => path_from(&path, state.transform),
                None => entry.canvas.path.clone(),
            };
            let at = Point::new(x, y);
            if !line {
                return path.contains(at, even_odd);
            }
            if state.transform.determinant() == 0.0 {
                return false;
            }
            let back = state.transform.inverse();
            let line: &Stroke = &state.line;
            let outline = stroke(back * path.shape(), line, &StrokeOpts::default(), 0.05);
            outline.winding(back * at) != 0
        };
        canvasRead = |s, ctx: Ctx<'js>, id: Id, x: i32, y: i32, w: u32, h: u32| {
            let mut all = s.canvases.borrow_mut();
            let pixels = all.get(&s.doc.borrow(), id.0).map(|e| e.canvas.read(x, y, w, h));
            ArrayBuffer::new(ctx, pixels.unwrap_or_default())
        };
        canvasWrite = |s, id: Id, data: ArrayBuffer<'_>, width: u32, place: Vec<i32>| {
            let [x, y, left, top, w, h] = place[..] else { return };
            let mut all = s.canvases.borrow_mut();
            if let Some(entry) = all.get(&s.doc.borrow(), id.0) {
                let part = (left as u32, top as u32, w as u32, h as u32);
                entry.canvas.write(buffer_bytes(&data), width, (x, y), part);
            }
        };
        canvasPng = |s, ctx: Ctx<'js>, id: Id| {
            let mut all = s.canvases.borrow_mut();
            let png = all.get(&s.doc.borrow(), id.0).and_then(|e| {
                let (w, h) = (e.canvas.width(), e.canvas.height());
                palmor_canvas::png(w, h, &e.canvas.read(0, 0, w, h))
            });
            ArrayBuffer::new(ctx, png.unwrap_or_default())
        };
        // Width, height and the RGBA pixels of an image, a canvas or a film
        canvasSource = |s, ctx: Ctx<'js>, id: Id| as Result<OrNull<List<(u32, u32, ArrayBuffer<'js>)>>> => {
            let picture = s.canvases.borrow_mut().picture(&s.doc.borrow(), id.0);
            let Some(picture) = picture else {
                return Ok(OrNull(None));
            };
            let (w, h) = (picture.width() as u32, picture.height() as u32);
            let pixels = palmor_canvas::plain_pixels(&picture);
            Ok(OrNull(Some(List((w, h, ArrayBuffer::new(ctx, pixels)?)))))
        };
        // The frame is finished: the page shows it, and the canvas starts empty again
        webglPresent = |s, id: Id, canvas: usize| {
            #[cfg(feature = "webgl")]
            if let Some(gl) = s.webgl.borrow().as_ref()
                && let Some((width, height, pixels)) = gl.picture(canvas, true)
            {
                let mut image = RasterImageData::new(width, height, Arc::new(pixels));
                image.premultiplied = true;
                s.doc.borrow_mut().set_element_pixels(id.0, image);
            }
            #[cfg(not(feature = "webgl"))]
            let _ = (id, canvas);
        };
        webglCopy = |s, id: Id, canvas: usize| {
            #[cfg(feature = "webgl")]
            if let Some(gl) = s.webgl.borrow().as_ref()
                && let Some(picture) = gl.picture(canvas, false)
            {
                s.canvases.borrow_mut().take_picture(&s.doc.borrow(), id.0, picture);
            }
            #[cfg(not(feature = "webgl"))]
            let _ = (id, canvas);
        };
        svgPath = |s, text: String| numbers_from(&BezPath::from_svg(&text).unwrap_or_default());
        cssColor = |s, text: String| OrNull(blitz_dom::parse_css_color(&text).map(|c| {
            let [r, g, b] = [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            let name = match c[3] >= 1.0 {
                true => format!("#{r:02x}{g:02x}{b:02x}"),
                false => format!("rgba({r}, {g}, {b}, {})", (c[3] * 1000.0).round() / 1000.0),
            };
            List((c[0], c[1], c[2], c[3], name))
        }));
    }
    Ok(())
}
