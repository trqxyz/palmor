//! WebGL on the OpenGL ES of the system.
//!
//! Every context draws to framebuffers of its own, without a window. The finished picture is
//! read back, and becomes the pixels of the `<canvas>`. `webgl.js` in palmor-js has the
//! JavaScript side: it collects calls in a list, keeps the state that WebGL can be asked for, and
//! refuses calls that would make a driver read memory that is not there.

mod gl;

#[cfg(all(unix, not(target_vendor = "apple")))]
mod egl;
#[cfg(not(all(unix, not(target_vendor = "apple"))))]
mod egl {
    use std::ffi::c_void;
    use std::rc::Rc;

    pub enum Display {}
    impl Display {
        pub fn open() -> Result<Rc<Self>, String> {
            Err("WebGL works only on Linux so far".into())
        }
    }
    pub enum Context {}
    impl Context {
        pub fn new(display: &Rc<Display>) -> Result<Self, String> {
            match **display {}
        }
        pub fn make_current(&self) -> bool {
            match *self {}
        }
        pub fn function(&self, _: &str) -> *const c_void {
            match *self {}
        }
    }
}

use egl::{Context, Display};
use gl::Gl;
use rquickjs::convert::List;
use rquickjs::{ArrayBuffer, Ctx, Function, Object, Result as Js};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};
use std::rc::Rc;

const FRAMEBUFFER: u32 = 0x8D40;
const READ_FRAMEBUFFER: u32 = 0x8CA8;
const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const RENDERBUFFER: u32 = 0x8D41;
const COLOR_ATTACHMENT0: u32 = 0x8CE0;
const COLOR_BUFFER_BIT: u32 = 0x4000;
const SCISSOR_TEST: u32 = 0x0C11;
const RASTERIZER_DISCARD: u32 = 0x8C89;
const PIXEL_PACK_BUFFER: u32 = 0x88EB;
const RGBA: u32 = 0x1908;
const UNSIGNED_BYTE: u32 = 0x1401;
const FLOAT: u32 = 0x1406;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;

/// What was given to `getContext`
#[derive(Clone, Copy)]
struct Attributes {
    alpha: bool,
    antialias: bool,
    premultiplied: bool,
    preserve: bool,
}

struct Canvas {
    gl: Gl,
    attributes: Attributes,
    size: (i32, i32),
    /// What `bindFramebuffer(…, null)` means, and its colour and depth buffers
    framebuffer: u32,
    buffers: [u32; 2],
    /// The picture with one sample in a pixel, when `framebuffer` has several
    resolved: Option<(u32, u32)>,
    syncs: Vec<*const c_void>,
    context: Context,
}

/// The pixels of a canvas: width, height and RGBA with the alpha multiplied in
pub type Picture = (u32, u32, Vec<u8>);

#[derive(Default)]
pub struct State {
    display: RefCell<Option<Rc<Display>>>,
    canvases: RefCell<Vec<Option<Canvas>>>,
    current: Cell<Option<usize>>,
}

impl State {
    pub fn new() -> Rc<Self> {
        Rc::default()
    }

    fn open(&self, size: (i32, i32), attributes: Attributes) -> Result<usize, String> {
        let mut display = self.display.borrow_mut();
        let display = match &*display {
            Some(display) => display.clone(),
            None => display.insert(Display::open()?).clone(),
        };
        let context = Context::new(&display)?;
        self.current.set(None);
        if !context.make_current() {
            return Err("the driver refused the OpenGL ES context".into());
        }
        let gl = Gl::load(|name| context.function(name))?;
        let mut canvas = Canvas {
            gl,
            attributes,
            size,
            framebuffer: 0,
            buffers: [0; 2],
            resolved: None,
            syncs: Vec::new(),
            context,
        };
        canvas.create_framebuffers()?;
        let mut canvases = self.canvases.borrow_mut();
        canvases.push(Some(canvas));
        self.current.set(Some(canvases.len() - 1));
        Ok(canvases.len() - 1)
    }

    /// Use a canvas, with its context as the current one
    fn with<T>(&self, id: usize, f: impl FnOnce(&mut Canvas) -> T) -> Option<T> {
        let mut canvases = self.canvases.borrow_mut();
        let canvas = canvases.get_mut(id)?.as_mut()?;
        if self.current.get() != Some(id) {
            self.current.set(None);
            if !canvas.context.make_current() {
                return None;
            }
            self.current.set(Some(id));
        }
        Some(f(canvas))
    }

    /// The canvas is gone, or the page lost its context on purpose
    pub fn close(&self, id: usize) {
        // The context of another one stays current for its own calls
        self.current.set(None);
        let canvas = self
            .canvases
            .borrow_mut()
            .get_mut(id)
            .and_then(Option::take);
        drop(canvas);
    }

    /// The finished picture. `present` ends the frame: the canvas starts empty again, unless the
    /// page asked to keep it.
    pub fn picture(&self, id: usize, present: bool) -> Option<Picture> {
        self.with(id, |canvas| canvas.picture(present))
    }
}

/// The value of a state that is one number
fn integer(gl: &Gl, name: u32) -> i32 {
    let mut value = [0; 16];
    // SAFETY: no state of OpenGL ES that is asked for here has more than four numbers
    unsafe { (gl.get_integerv)(name, value.as_mut_ptr()) };
    value[0]
}

impl Canvas {
    fn create_framebuffers(&mut self) -> Result<(), String> {
        let gl = &self.gl;
        let mut ids = [0; 2];
        // SAFETY: the context is current, and the pointers are to live arrays of these lengths
        unsafe {
            (gl.gen_framebuffers)(1, ids.as_mut_ptr());
            self.framebuffer = ids[0];
            (gl.gen_renderbuffers)(2, self.buffers.as_mut_ptr());
            if self.attributes.antialias {
                (gl.gen_framebuffers)(1, ids.as_mut_ptr());
                (gl.gen_renderbuffers)(1, ids.as_mut_ptr().add(1));
                self.resolved = Some((ids[0], ids[1]));
            }
        }
        self.resize(self.size);
        let gl = &self.gl;
        // SAFETY: as above
        unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, self.framebuffer);
            if (gl.check_framebuffer_status)(FRAMEBUFFER) != 0x8CD5 {
                return Err("the driver cannot draw to a framebuffer of this size".into());
            }
            (gl.viewport)(0, 0, self.size.0, self.size.1);
            (gl.scissor)(0, 0, self.size.0, self.size.1);
        }
        Ok(())
    }

    fn resize(&mut self, size: (i32, i32)) {
        let gl = &self.gl;
        let max = integer(gl, 0x84E8).max(1);
        self.size = (size.0.clamp(1, max), size.1.clamp(1, max));
        let (w, h) = self.size;
        let samples = match self.resolved {
            Some(_) => integer(gl, 0x8D57).min(4),
            None => 0,
        };
        let color = if self.attributes.alpha {
            0x8058
        } else {
            0x8051
        };
        let bound = integer(gl, 0x8CA7) as u32;
        let read = integer(gl, 0x8CAA) as u32;
        let draw = integer(gl, 0x8CA6) as u32;
        // SAFETY: the context is current, and all objects are its own
        unsafe {
            for (buffer, format) in [(self.buffers[0], color), (self.buffers[1], 0x88F0)] {
                (gl.bind_renderbuffer)(RENDERBUFFER, buffer);
                (gl.renderbuffer_storage_multisample)(RENDERBUFFER, samples, format, w, h);
            }
            (gl.bind_framebuffer)(FRAMEBUFFER, self.framebuffer);
            for (place, buffer) in [(COLOR_ATTACHMENT0, 0), (0x821A, 1)] {
                (gl.framebuffer_renderbuffer)(
                    FRAMEBUFFER,
                    place,
                    RENDERBUFFER,
                    self.buffers[buffer],
                );
            }
            if let Some((framebuffer, buffer)) = self.resolved {
                (gl.bind_renderbuffer)(RENDERBUFFER, buffer);
                (gl.renderbuffer_storage)(RENDERBUFFER, color, w, h);
                (gl.bind_framebuffer)(FRAMEBUFFER, framebuffer);
                (gl.framebuffer_renderbuffer)(FRAMEBUFFER, COLOR_ATTACHMENT0, RENDERBUFFER, buffer);
            }
            (gl.bind_renderbuffer)(RENDERBUFFER, bound);
        }
        self.clear_all();
        // SAFETY: as above
        unsafe {
            (self.gl.bind_framebuffer)(READ_FRAMEBUFFER, read);
            (self.gl.bind_framebuffer)(DRAW_FRAMEBUFFER, draw);
        }
    }

    /// Empty the canvas, whatever the page has set. Leaves its framebuffer bound.
    fn clear_all(&self) {
        let gl = &self.gl;
        let mut color = [0f32; 4];
        let mut depth = [0f32; 4];
        let mut mask = [0i32; 4];
        // SAFETY: the context is current, and the arrays are as long as these states
        unsafe {
            (gl.get_floatv)(0x0C22, color.as_mut_ptr());
            (gl.get_floatv)(0x0B73, depth.as_mut_ptr());
            (gl.get_integerv)(0x0C23, mask.as_mut_ptr());
            let stencil = integer(gl, 0x0B91);
            let (front, back) = (integer(gl, 0x0B98), integer(gl, 0x8CA5));
            let depth_mask = integer(gl, 0x0B72) != 0;
            let scissor = (gl.is_enabled)(SCISSOR_TEST) != 0;
            let discard = (gl.is_enabled)(RASTERIZER_DISCARD) != 0;

            (gl.bind_framebuffer)(FRAMEBUFFER, self.framebuffer);
            (gl.disable)(SCISSOR_TEST);
            (gl.disable)(RASTERIZER_DISCARD);
            (gl.color_mask)(1, 1, 1, 1);
            (gl.depth_mask)(1);
            (gl.stencil_mask)(u32::MAX);
            (gl.clear_color)(0.0, 0.0, 0.0, 0.0);
            (gl.clear_depthf)(1.0);
            (gl.clear_stencil)(0);
            (gl.clear)(COLOR_BUFFER_BIT | 0x100 | 0x400);

            (gl.clear_color)(color[0], color[1], color[2], color[3]);
            (gl.clear_depthf)(depth[0]);
            (gl.clear_stencil)(stencil);
            let [r, g, b, a] = mask.map(|v| (v != 0) as u8);
            (gl.color_mask)(r, g, b, a);
            (gl.depth_mask)(depth_mask as u8);
            (gl.stencil_mask_separate)(0x0404, front as u32);
            (gl.stencil_mask_separate)(0x0405, back as u32);
            if scissor {
                (gl.enable)(SCISSOR_TEST);
            }
            if discard {
                (gl.enable)(RASTERIZER_DISCARD);
            }
        }
    }

    /// Bind a framebuffer for reading that has the picture with one sample in a pixel
    fn bind_resolved(&self) {
        let gl = &self.gl;
        // SAFETY: the context is current, and the framebuffers have the same size and format
        unsafe {
            (gl.bind_framebuffer)(READ_FRAMEBUFFER, self.framebuffer);
            let Some((resolved, _)) = self.resolved else {
                return;
            };
            let draw = integer(gl, 0x8CA6) as u32;
            let scissor = (gl.is_enabled)(SCISSOR_TEST) != 0;
            (gl.bind_framebuffer)(DRAW_FRAMEBUFFER, resolved);
            (gl.disable)(SCISSOR_TEST);
            let (w, h) = self.size;
            (gl.blit_framebuffer)(0, 0, w, h, 0, 0, w, h, COLOR_BUFFER_BIT, 0x2600);
            if scissor {
                (gl.enable)(SCISSOR_TEST);
            }
            (gl.bind_framebuffer)(DRAW_FRAMEBUFFER, draw);
            (gl.bind_framebuffer)(READ_FRAMEBUFFER, resolved);
        }
    }

    fn picture(&mut self, present: bool) -> Picture {
        let gl = &self.gl;
        let (w, h) = self.size;
        let row = w as usize * 4;
        let mut pixels = vec![0u8; row * h as usize];
        let read = integer(gl, 0x8CAA) as u32;
        let draw = integer(gl, 0x8CA6) as u32;
        let packed = integer(gl, 0x88ED) as u32;
        self.bind_resolved();
        // SAFETY: `pixels` has room for this size without padding
        unsafe {
            (gl.bind_buffer)(PIXEL_PACK_BUFFER, 0);
            self.set_store(&PACK, [4, 0, 0, 0, 0, 0]);
            (gl.read_pixels)(0, 0, w, h, RGBA, UNSIGNED_BYTE, pixels.as_mut_ptr().cast());
            (gl.bind_buffer)(PIXEL_PACK_BUFFER, packed);
        }
        if present && !self.attributes.preserve {
            self.clear_all();
        }
        // SAFETY: these were bound before
        unsafe {
            (gl.bind_framebuffer)(READ_FRAMEBUFFER, read);
            (gl.bind_framebuffer)(DRAW_FRAMEBUFFER, draw);
        }
        // OpenGL starts at the bottom
        let (top, bottom) = pixels.split_at_mut(row * (h as usize / 2));
        for (a, b) in top
            .chunks_exact_mut(row)
            .zip(bottom.chunks_exact_mut(row).rev())
        {
            a.swap_with_slice(b);
        }
        if self.attributes.alpha && !self.attributes.premultiplied {
            premultiply(&mut pixels);
        }
        if self.attributes.alpha && self.attributes.premultiplied {
            // A page can write colours that are brighter than their alpha allows
            for p in pixels.as_chunks_mut::<4>().0 {
                let a = p[3];
                p[0] = p[0].min(a);
                p[1] = p[1].min(a);
                p[2] = p[2].min(a);
            }
        }
        (w as u32, h as u32, pixels)
    }

    /// Alignment, row length, image height and what to skip: pixels, rows, images
    unsafe fn set_store(&self, names: &[u32; 6], values: [i32; 6]) {
        for (name, value) in names.iter().zip(values) {
            if *name != 0 {
                // SAFETY: the context is current
                unsafe { (self.gl.pixel_storei)(*name, value) };
            }
        }
    }
}

const PACK: [u32; 6] = [0x0D05, 0x0D02, 0, 0x0D04, 0x0D03, 0];
const UNPACK: [u32; 6] = [0x0CF5, 0x0CF2, 0x806E, 0x0CF4, 0x0CF3, 0x806D];

impl Drop for Canvas {
    fn drop(&mut self) {
        // Its objects go with the context
        self.syncs.clear();
    }
}

fn premultiply(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}

/// The size of a pixel in bytes, and of its parts. `None` for what WebGL does not know.
fn pixel_size(format: u32, kind: u32) -> Option<usize> {
    let packed = match kind {
        0x8363 | 0x8033 | 0x8034 => 2,
        0x8368 | 0x8C3B | 0x8C3E | 0x84FA => 4,
        0x8DAD => 8,
        _ => 0,
    };
    if packed > 0 {
        return Some(packed);
    }
    let parts = match format {
        0x1903 | 0x1906 | 0x1909 | 0x8D94 | 0x1902 => 1,
        0x8227 | 0x8228 | 0x190A => 2,
        0x1907 | 0x8D98 | 0x8C40 => 3,
        0x1908 | 0x8D99 | 0x8C42 => 4,
        _ => return None,
    };
    let size = match kind {
        0x1400 | 0x1401 => 1,
        0x1402 | 0x1403 | 0x140B | 0x8D61 => 2,
        0x1404..=0x1406 => 4,
        _ => return None,
    };
    Some(parts * size)
}

/// How pixels lie in memory
struct Pixels {
    pixel: usize,
    /// From the start of a row to the start of the next
    stride: usize,
    /// From the start of an image to the start of the next
    image: usize,
    start: usize,
    /// From the first byte of the memory to the last one that is used
    total: usize,
}

impl Pixels {
    fn new(size: [i32; 3], format: u32, kind: u32, store: [i32; 6]) -> Option<Self> {
        let pixel = pixel_size(format, kind)?;
        let [w, h, d] = size.map(|v| v.max(0) as usize);
        let [alignment, row, rows, skip_pixels, skip_rows, skip_images] =
            store.map(|v| v.max(0) as usize);
        let row = if row > 0 { row } else { w };
        let rows = if rows > 0 { rows } else { h };
        let stride = row
            .checked_mul(pixel)?
            .next_multiple_of(alignment.clamp(1, 8));
        let image = stride.checked_mul(rows)?;
        let start = image
            .checked_mul(skip_images)?
            .checked_add(stride.checked_mul(skip_rows)?)?
            .checked_add(pixel.checked_mul(skip_pixels)?)?;
        let total = match w == 0 || h == 0 || d == 0 {
            true => 0,
            false => start
                .checked_add(image.checked_mul(d - 1)?)?
                .checked_add(stride.checked_mul(h - 1)?)?
                .checked_add(w * pixel)?,
        };
        Some(Self {
            pixel,
            stride,
            image,
            start,
            total,
        })
    }
}

/// A part of an array buffer. Empty when it is not inside.
fn part<'a>(buffer: &'a ArrayBuffer<'_>, start: usize, length: usize) -> &'a [u8] {
    // SAFETY: no JavaScript runs while the bytes are used
    let bytes = unsafe { buffer.as_bytes() }.unwrap_or_default();
    let end = start.saturating_add(length);
    bytes.get(start..end).unwrap_or_default()
}

fn six(values: &[f64]) -> [i32; 6] {
    std::array::from_fn(|i| values.get(i).copied().unwrap_or(0.0) as i32)
}

/// The numbers of `texture` in `webgl.js`
#[derive(Clone, Copy)]
struct TextureCall<'a> {
    kind: u32,
    numbers: &'a [f64],
    store: [i32; 6],
    flip: bool,
    premultiply: bool,
}

impl Canvas {
    /// `data` is `Ok` with bytes, or `Err` with a place in the bound buffer
    fn texture(&self, call: TextureCall, data: Result<Option<&[u8]>, usize>) -> u32 {
        let gl = &self.gl;
        let n = |i: usize| call.numbers.get(i).copied().unwrap_or(0.0) as i64 as i32;
        let u = |i: usize| n(i) as u32;
        let has_buffer = integer(gl, 0x88EF) != 0;
        if has_buffer != data.is_err() && !matches!(data, Ok(None)) {
            return INVALID_OPERATION;
        }
        let compressed = call.kind >= 4;
        let is_new = matches!(call.kind, 0 | 2);
        let mut copy = Vec::new();
        let mut store = call.store;
        let pointer: *const c_void = match data {
            Err(offset) => offset as *const c_void,
            Ok(None) if is_new && !has_buffer => null(),
            Ok(None) => {
                return if has_buffer {
                    INVALID_OPERATION
                } else {
                    INVALID_VALUE
                };
            }
            Ok(Some(bytes)) if compressed => bytes.as_ptr().cast(),
            Ok(Some(bytes)) => {
                let (size, format, kind) = match call.kind {
                    0 => ([n(3), n(4), 1], u(6), u(7)),
                    1 => ([n(4), n(5), 1], u(6), u(7)),
                    2 => ([n(3), n(4), n(5)], u(7), u(8)),
                    _ => ([n(5), n(6), n(7)], u(8), u(9)),
                };
                let Some(pixels) = Pixels::new(size, format, kind, store) else {
                    return INVALID_ENUM;
                };
                if bytes.len() < pixels.total {
                    return INVALID_OPERATION;
                }
                if (call.flip || call.premultiply) && pixels.total > 0 {
                    copy = rearranged(bytes, &pixels, size, (format, kind), call);
                    store = [1, 0, 0, 0, 0, 0];
                }
                match copy.is_empty() {
                    true => bytes.as_ptr().cast(),
                    false => copy.as_ptr().cast(),
                }
            }
        };
        let length = match data {
            Ok(Some(bytes)) => bytes.len() as i32,
            _ => call.numbers.last().copied().unwrap_or(0.0) as i32,
        };
        // SAFETY: the context is current. The size of the memory was checked above, and the
        // driver checks the length of compressed data and places in buffers.
        unsafe {
            self.set_store(&UNPACK, store);
            match call.kind {
                0 => (gl.tex_image_2d)(u(0), n(1), n(2), n(3), n(4), n(5), u(6), u(7), pointer),
                1 => (gl.tex_sub_image_2d)(u(0), n(1), n(2), n(3), n(4), n(5), u(6), u(7), pointer),
                2 => (gl.tex_image_3d)(
                    u(0),
                    n(1),
                    n(2),
                    n(3),
                    n(4),
                    n(5),
                    n(6),
                    u(7),
                    u(8),
                    pointer,
                ),
                3 => (gl.tex_sub_image_3d)(
                    u(0),
                    n(1),
                    n(2),
                    n(3),
                    n(4),
                    n(5),
                    n(6),
                    n(7),
                    u(8),
                    u(9),
                    pointer,
                ),
                4 => (gl.compressed_tex_image_2d)(
                    u(0),
                    n(1),
                    u(2),
                    n(3),
                    n(4),
                    n(5),
                    length,
                    pointer,
                ),
                5 => (gl.compressed_tex_sub_image_2d)(
                    u(0),
                    n(1),
                    n(2),
                    n(3),
                    n(4),
                    n(5),
                    u(6),
                    length,
                    pointer,
                ),
                6 => (gl.compressed_tex_image_3d)(
                    u(0),
                    n(1),
                    u(2),
                    n(3),
                    n(4),
                    n(5),
                    n(6),
                    length,
                    pointer,
                ),
                _ => (gl.compressed_tex_sub_image_3d)(
                    u(0),
                    n(1),
                    n(2),
                    n(3),
                    n(4),
                    n(5),
                    n(6),
                    n(7),
                    u(8),
                    length,
                    pointer,
                ),
            }
        }
        0
    }

    fn read(
        &self,
        area: [i32; 4],
        format: u32,
        kind: u32,
        store: [i32; 6],
        canvas: bool,
        out: &mut [u8],
    ) -> u32 {
        let gl = &self.gl;
        let [x, y, w, h] = area;
        let Some(pixels) = Pixels::new([w, h, 1], format, kind, store) else {
            return INVALID_ENUM;
        };
        if out.len() < pixels.total || integer(gl, 0x88ED) != 0 {
            return INVALID_OPERATION;
        }
        let bound = integer(gl, 0x8CAA) as u32;
        if canvas {
            self.bind_resolved();
        }
        // SAFETY: `out` has room for this area, as was checked
        unsafe {
            self.set_store(&PACK, store);
            (gl.read_pixels)(x, y, w, h, format, kind, out.as_mut_ptr().cast());
            if canvas {
                (gl.bind_framebuffer)(READ_FRAMEBUFFER, bound);
            }
        }
        0
    }

    /// States and parameters that are numbers. `which` is the function.
    fn get(&self, which: u32, a: u32, b: u32, c: u32, count: usize) -> Vec<f64> {
        let gl = &self.gl;
        // More than any driver writes
        let mut ints = vec![0i32; 1024];
        let mut floats = [0f32; 64];
        let count = count.clamp(1, 1024);
        // SAFETY: the context is current, and the arrays are longer than any of these states
        unsafe {
            let i = ints.as_mut_ptr();
            let f = floats.as_mut_ptr();
            let mut is_float = false;
            match which {
                // The formats of compressed textures
                0 if a == 0x86A3 && integer(gl, 0x86A2) > 1024 => return Vec::new(),
                0 => (gl.get_integerv)(a, i),
                1 => {
                    is_float = true;
                    (gl.get_floatv)(a, f)
                }
                2 => (gl.get_shaderiv)(a, b, i),
                3 => (gl.get_programiv)(a, b, i),
                4 => (gl.get_buffer_parameteriv)(a, b, i),
                5 => (gl.get_renderbuffer_parameteriv)(a, b, i),
                6 => {
                    is_float = true;
                    (gl.get_tex_parameterfv)(a, b, f)
                }
                7 => (gl.get_framebuffer_attachment)(a, b, c, i),
                8 => {
                    is_float = true;
                    (gl.get_vertex_attribfv)(a, b, f)
                }
                9 => {
                    is_float = true;
                    (gl.get_sampler_parameterfv)(a, b, f)
                }
                10 => (gl.get_query_objectuiv)(a, b, i.cast()),
                11 => (gl.get_internalformativ)(a, b, c, 1024, i),
                12 => {
                    // The indices are as many as the block has uniforms
                    let mut uniforms = 0;
                    (gl.get_active_uniform_blockiv)(a, b, 0x8A42, &mut uniforms);
                    if uniforms > 1024 {
                        ints.resize(uniforms as usize, 0);
                    }
                    (gl.get_active_uniform_blockiv)(a, b, c, ints.as_mut_ptr())
                }
                13 => (gl.get_active_uniformsiv)(a, 1, &b, c, i),
                14 => (gl.get_integeri_v)(a, b, i),
                15 => {
                    is_float = true;
                    (gl.get_uniformfv)(a, b as i32, f)
                }
                16 => (gl.get_uniformiv)(a, b as i32, i),
                17 => (gl.get_uniformuiv)(a, b as i32, i.cast()),
                18 => {
                    let mut pointer = null();
                    (gl.get_vertex_attrib_pointerv)(a, b, &mut pointer);
                    return vec![pointer as usize as f64];
                }
                19 => {
                    (gl.get_shader_precision_format)(a, b, i, i.add(2));
                }
                _ => {}
            }
            match is_float {
                true => floats.iter().take(count).map(|v| *v as f64).collect(),
                false => ints.iter().take(count).map(|v| *v as f64).collect(),
            }
        }
    }

    /// Name, size and type of the variables of a program
    fn active(&self, which: u32, program: u32, index: u32) -> (String, i32, u32) {
        let gl = &self.gl;
        let mut name = [0u8; 1024];
        let (mut length, mut size, mut kind) = (0, 0, 0);
        let out = name.as_mut_ptr().cast::<c_char>();
        // SAFETY: the driver writes at most 1024 bytes, with a zero at the end
        unsafe {
            match which {
                0 => (gl.get_active_attrib)(
                    program,
                    index,
                    1024,
                    &mut length,
                    &mut size,
                    &mut kind,
                    out,
                ),
                1 => (gl.get_active_uniform)(
                    program,
                    index,
                    1024,
                    &mut length,
                    &mut size,
                    &mut kind,
                    out,
                ),
                2 => (gl.get_transform_feedback_varying)(
                    program,
                    index,
                    1024,
                    &mut length,
                    &mut size,
                    &mut kind,
                    out,
                ),
                _ => (gl.get_active_uniform_block_name)(program, index, 1024, &mut length, out),
            }
        }
        let name = &name[..length.clamp(0, 1023) as usize];
        (String::from_utf8_lossy(name).into_owned(), size, kind)
    }

    fn text(&self, which: u32, object: u32) -> String {
        let gl = &self.gl;
        // SAFETY: the driver writes at most as many bytes as it is told
        unsafe {
            if which == 0 {
                let text = (gl.get_string)(object);
                return match text.is_null() {
                    true => String::new(),
                    false => CStr::from_ptr(text).to_string_lossy().into_owned(),
                };
            }
            let mut length = 0;
            let (measure, read) = match which {
                1 => (gl.get_shaderiv, gl.get_shader_info_log),
                _ => (gl.get_programiv, gl.get_program_info_log),
            };
            measure(object, 0x8B84, &mut length);
            let mut text = vec![0u8; length.max(0) as usize + 1];
            let mut written = 0;
            read(
                object,
                text.len() as i32,
                &mut written,
                text.as_mut_ptr().cast(),
            );
            text.truncate(written.max(0) as usize);
            String::from_utf8_lossy(&text).into_owned()
        }
    }

    fn create(&self, kind: u32) -> u32 {
        let gl = &self.gl;
        let mut id = 0;
        let create = match kind {
            0 => gl.gen_buffers,
            1 => gl.gen_framebuffers,
            2 => gl.gen_renderbuffers,
            3 => gl.gen_textures,
            4 => gl.gen_vertex_arrays,
            5 => gl.gen_samplers,
            6 => gl.gen_queries,
            _ => gl.gen_transform_feedbacks,
        };
        // SAFETY: the context is current, and there is room for one number
        unsafe { create(1, &mut id) };
        id
    }

    fn delete(&self, kind: u32, id: u32) {
        let gl = &self.gl;
        let delete = match kind {
            0 => gl.delete_buffers,
            1 => gl.delete_framebuffers,
            2 => gl.delete_renderbuffers,
            3 => gl.delete_textures,
            4 => gl.delete_vertex_arrays,
            5 => gl.delete_samplers,
            6 => gl.delete_queries,
            _ => gl.delete_transform_feedbacks,
        };
        // SAFETY: the context is current, and there is one number
        unsafe { delete(1, &id) };
    }

    fn location(&self, which: u32, program: u32, name: &str) -> f64 {
        let Ok(name) = CString::new(name) else {
            return -1.0;
        };
        let gl = &self.gl;
        // SAFETY: the name ends with a zero
        unsafe {
            match which {
                0 => (gl.get_attrib_location)(program, name.as_ptr()) as f64,
                1 => (gl.get_uniform_location)(program, name.as_ptr()) as f64,
                2 => (gl.get_frag_data_location)(program, name.as_ptr()) as f64,
                _ => (gl.get_uniform_block_index)(program, name.as_ptr()) as f64,
            }
        }
    }
}

/// Rows without gaps between them, from the bottom up and with the alpha multiplied in, as
/// `UNPACK_FLIP_Y_WEBGL` and `UNPACK_PREMULTIPLY_ALPHA_WEBGL` ask for
fn rearranged(
    bytes: &[u8],
    from: &Pixels,
    size: [i32; 3],
    (format, kind): (u32, u32),
    call: TextureCall,
) -> Vec<u8> {
    let [w, h, d] = size.map(|v| v.max(0) as usize);
    let row = w * from.pixel;
    let mut out = Vec::with_capacity(row * h * d);
    for z in 0..d {
        for y in 0..h {
            let y = if call.flip { h - 1 - y } else { y };
            let at = from.start + z * from.image + y * from.stride;
            out.extend_from_slice(&bytes[at..at + row]);
        }
    }
    if call.premultiply && format == RGBA {
        if kind == UNSIGNED_BYTE {
            premultiply(&mut out);
        } else if kind == FLOAT {
            for p in out.as_chunks_mut::<16>().0 {
                let read = |i: usize| f32::from_ne_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
                let a = read(12);
                let colors = [read(0) * a, read(4) * a, read(8) * a];
                for (i, c) in colors.iter().enumerate() {
                    p[i * 4..i * 4 + 4].copy_from_slice(&c.to_ne_bytes());
                }
            }
        }
    }
    out
}

/// The functions that `webgl.js` needs
pub fn table<'js>(ctx: &Ctx<'js>, state: &Rc<State>) -> Js<Object<'js>> {
    let t = Object::new(ctx.clone())?;
    macro_rules! define {
        ($($name:ident = |$s:ident $(, $arg:ident: $ty:ty)*| -> $ret:ty $body:block)*) => {$(
            t.set(stringify!($name), Function::new(ctx.clone(), {
                let $s = state.clone();
                move |$($arg: $ty),*| -> $ret { let _ = &$s; $body }
            })?)?;
        )*};
    }
    // Name, types of the arguments and whether it returns something, separated by spaces
    let names = gl::SIMPLE.iter().map(|(name, types, returns)| {
        format!("{} {} {}", &name[2..], *returns as u8, types.join(" "))
    });
    t.set("names", names.collect::<Vec<_>>())?;

    define! {
        // The number of the canvas and its framebuffer, or why there is none
        open = |s, w: i32, h: i32, alpha: bool, antialias: bool, premultiplied: bool, preserve: bool| -> List<(i32, u32, String)> {
            let attributes = Attributes { alpha, antialias, premultiplied, preserve };
            List(match s.open((w, h), attributes) {
                Ok(id) => (id as i32, s.with(id, |c| c.framebuffer).unwrap_or(0), String::new()),
                Err(error) => (-1, 0, error),
            })
        }
        close = |s, id: usize| -> () { s.close(id) }
        resize = |s, id: usize, w: i32, h: i32| -> () { s.with(id, |c| c.resize((w, h))); }
        run = |s, id: usize, ops: ArrayBuffer<'js>, count: usize| -> f64 {
            // SAFETY: no JavaScript runs while the numbers are read
            let bytes = unsafe { ops.as_bytes() }.unwrap_or_default();
            let ops: Vec<f64> = bytes.as_chunks::<8>().0.iter().take(count).map(|b| f64::from_ne_bytes(*b)).collect();
            // SAFETY: `with` makes the context current
            s.with(id, |c| unsafe { c.gl.run(&ops) }).unwrap_or(0.0)
        }
        create = |s, id: usize, kind: u32| -> u32 { s.with(id, |c| c.create(kind)).unwrap_or(0) }
        remove = |s, id: usize, kind: u32, object: u32| -> () { s.with(id, |c| c.delete(kind, object)); }
        text = |s, id: usize, which: u32, object: u32| -> String { s.with(id, |c| c.text(which, object)).unwrap_or_default() }
        get = |s, id: usize, which: u32, a: f64, b: f64, c: f64, count: usize| -> Vec<f64> {
            let [a, b, c] = [a, b, c].map(|v| v as i64 as u32);
            s.with(id, |canvas| canvas.get(which, a, b, c, count)).unwrap_or_default()
        }
        active = |s, id: usize, which: u32, program: u32, index: u32| -> List<(String, i32, u32)> {
            List(s.with(id, |c| c.active(which, program, index)).unwrap_or_default())
        }
        location = |s, id: usize, which: u32, program: u32, name: String| -> f64 {
            s.with(id, |c| c.location(which, program, &name)).unwrap_or(-1.0)
        }
        attribute = |s, id: usize, program: u32, index: u32, name: String| -> () {
            let name = CString::new(name).unwrap_or_default();
            // SAFETY: the name ends with a zero
            s.with(id, |c| unsafe { (c.gl.bind_attrib_location)(program, index, name.as_ptr()) });
        }
        source = |s, id: usize, shader: u32, text: String| -> () {
            let (pointer, length) = (text.as_ptr().cast::<c_char>(), text.len() as i32);
            // SAFETY: the driver copies the text, whose length it is told
            s.with(id, |c| unsafe { (c.gl.shader_source)(shader, 1, &pointer, &length) });
        }
        varyings = |s, id: usize, program: u32, names: Vec<String>, mode: u32| -> () {
            let names: Vec<_> = names.into_iter().map(|n| CString::new(n).unwrap_or_default()).collect();
            let pointers: Vec<_> = names.iter().map(|n| n.as_ptr()).collect();
            // SAFETY: the names end with a zero
            s.with(id, |c| unsafe { (c.gl.transform_feedback_varyings)(program, pointers.len() as i32, pointers.as_ptr(), mode) });
        }
        indices = |s, id: usize, program: u32, names: Vec<String>| -> Vec<u32> {
            let names: Vec<_> = names.into_iter().map(|n| CString::new(n).unwrap_or_default()).collect();
            let pointers: Vec<_> = names.iter().map(|n| n.as_ptr()).collect();
            let mut out = vec![u32::MAX; names.len()];
            // SAFETY: the names end with a zero, and there is room for all numbers
            s.with(id, |c| unsafe { (c.gl.get_uniform_indices)(program, pointers.len() as i32, pointers.as_ptr(), out.as_mut_ptr()) });
            out
        }
        // `bufferData` with a size
        reserve = |s, id: usize, target: u32, size: f64, usage: u32| -> () {
            // SAFETY: without data the driver only makes room
            s.with(id, |c| unsafe { (c.gl.buffer_data)(target, size as isize, null(), usage) });
        }
        // `bufferData`, or `bufferSubData` with a place
        fill = |s, id: usize, target: u32, place: f64, data: ArrayBuffer<'js>, start: usize, length: usize, usage: u32| -> () {
            let bytes = part(&data, start, length);
            // SAFETY: the driver copies the bytes, whose number it is told
            s.with(id, |c| unsafe {
                match place >= 0.0 {
                    true => (c.gl.buffer_sub_data)(target, place as isize, bytes.len() as isize, bytes.as_ptr().cast()),
                    false => (c.gl.buffer_data)(target, bytes.len() as isize, bytes.as_ptr().cast(), usage),
                }
            });
        }
        readBuffer = |s, id: usize, target: u32, place: f64, length: usize| -> Vec<u8> {
            s.with(id, |c| {
                let mut size = 0;
                // SAFETY: only what is inside of the buffer is mapped and read
                unsafe {
                    (c.gl.get_buffer_parameteriv)(target, 0x8764, &mut size);
                    if length == 0 || place < 0.0 || place + length as f64 > size as f64 {
                        return Vec::new();
                    }
                    let mapped = (c.gl.map_buffer_range)(target, place as isize, length as isize, 1);
                    if mapped.is_null() {
                        return Vec::new();
                    }
                    let bytes = std::slice::from_raw_parts(mapped.cast::<u8>(), length).to_vec();
                    (c.gl.unmap_buffer)(target);
                    bytes
                }
            }).unwrap_or_default()
        }
        // Every kind of texture data. Returns an error of WebGL, or 0.
        texture = |s, id: usize, kind: u32, numbers: Vec<f64>, store: Vec<f64>, data: Option<ArrayBuffer<'js>>, start: f64, length: usize| -> u32 {
            let call = TextureCall {
                kind,
                numbers: &numbers,
                store: six(&store),
                flip: store.get(6) == Some(&1.0),
                premultiply: store.get(7) == Some(&1.0),
            };
            let data = match &data {
                Some(buffer) => Ok(Some(part(buffer, start as usize, length))),
                None if start >= 0.0 => Err(start as usize),
                None => Ok(None),
            };
            s.with(id, |c| c.texture(call, data)).unwrap_or(0)
        }
        // RGBA bytes as another format, for pictures. `as_float` makes numbers from 0 to 1.
        convert = |_s, ctx: Ctx<'js>, rgba: ArrayBuffer<'js>, format: u32, as_float: bool, premultiplied: bool| -> Js<ArrayBuffer<'js>> {
            // SAFETY: the bytes are copied before JavaScript runs again
            let mut bytes = unsafe { rgba.as_bytes() }.unwrap_or_default().to_vec();
            if premultiplied {
                premultiply(&mut bytes);
            }
            let parts: &[usize] = match format {
                0x1903 | 0x8D94 | 0x1909 => &[0],
                0x1906 => &[3],
                0x190A => &[0, 3],
                0x8227 | 0x8228 => &[0, 1],
                0x1907 | 0x8D98 | 0x8C40 => &[0, 1, 2],
                _ => &[0, 1, 2, 3],
            };
            if parts.len() < 4 {
                bytes = bytes.as_chunks::<4>().0.iter().flat_map(|p| parts.iter().map(|i| p[*i])).collect();
            }
            if as_float {
                bytes = bytes.iter().flat_map(|v| (*v as f32 / 255.0).to_ne_bytes()).collect();
            }
            ArrayBuffer::new(ctx, bytes)
        }
        // Reads into the buffer, or into the bound one at `start` without it
        read = |s, id: usize, numbers: Vec<f64>, store: Vec<f64>, canvas: bool, data: Option<ArrayBuffer<'js>>, start: usize, length: usize| -> u32 {
            let n = |i: usize| numbers.get(i).copied().unwrap_or(0.0) as i64 as i32;
            let area = [n(0), n(1), n(2), n(3)];
            let (format, kind) = (n(4) as u32, n(5) as u32);
            s.with(id, |c| {
                let Some(raw) = data.as_ref().and_then(|d| d.as_raw()) else {
                    if integer(&c.gl, 0x88ED) == 0 {
                        return INVALID_OPERATION;
                    }
                    let bound = integer(&c.gl, 0x8CAA) as u32;
                    if canvas {
                        c.bind_resolved();
                    }
                    // SAFETY: a buffer is bound, and the driver checks its size
                    unsafe {
                        c.set_store(&PACK, six(&store));
                        (c.gl.read_pixels)(area[0], area[1], area[2], area[3], format, kind, start as *mut c_void);
                        (c.gl.bind_framebuffer)(READ_FRAMEBUFFER, bound);
                    }
                    return 0;
                };
                if start.checked_add(length).is_none_or(|end| end > raw.len()) {
                    return INVALID_OPERATION;
                }
                // SAFETY: the part is inside of the buffer, and no JavaScript runs meanwhile
                let out = unsafe { std::slice::from_raw_parts_mut(raw.as_ptr().cast::<u8>().add(start), length) };
                c.read(area, format, kind, six(&store), canvas, out)
            }).unwrap_or(0)
        }
        // For `copyTexImage2D`: read from the picture with one sample. The caller binds again.
        bindResolved = |s, id: usize| -> () { s.with(id, |c| c.bind_resolved()); }
        fence = |s, id: usize| -> u32 {
            s.with(id, |c| {
                // SAFETY: these are the only values that OpenGL ES has
                c.syncs.push(unsafe { (c.gl.fence_sync)(0x9117, 0) });
                c.syncs.len() as u32
            }).unwrap_or(0)
        }
        // 0 deletes, 1 waits here, 2 lets the driver wait
        sync = |s, id: usize, what: u32, sync: usize, flags: u32, nanoseconds: f64| -> u32 {
            s.with(id, |c| {
                let Some(place) = sync.checked_sub(1).and_then(|i| c.syncs.get_mut(i)) else {
                    return 0x911D;
                };
                let sync = *place;
                if sync.is_null() {
                    return 0x911D;
                }
                // SAFETY: the sync is alive, as it is set to null when it is deleted
                unsafe {
                    match what {
                        0 => {
                            *place = null_mut();
                            (c.gl.delete_sync)(sync);
                            0
                        }
                        1 => (c.gl.client_wait_sync)(sync, flags, nanoseconds.max(0.0) as u64),
                        _ => {
                            (c.gl.wait_sync)(sync, 0, u64::MAX);
                            0
                        }
                    }
                }
            }).unwrap_or(0x911D)
        }
    }
    Ok(t)
}
