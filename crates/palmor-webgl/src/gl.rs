//! The functions of OpenGL ES 3.0, and running lists of calls to them

use std::ffi::{c_char, c_void};

/// The number of an object, of which JavaScript sends the wrapper
pub type Obj = u32;
/// The place of a uniform. Calls with `null` do nothing.
pub type Loc = i32;
/// A place in the bound buffer
pub type Offset = *const c_void;

/// Every argument arrives as a JavaScript number
pub trait FromNumber {
    fn from_number(value: f64) -> Self;
}
macro_rules! from_number {
    ($($ty:ty = $convert:expr;)*) => {$(
        impl FromNumber for $ty {
            #[inline(always)]
            fn from_number(value: f64) -> Self { ($convert)(value) }
        }
    )*};
}
from_number! {
    i32 = |v: f64| v as i64 as i32;
    u32 = |v: f64| v as i64 as u32;
    u8 = |v: f64| (v != 0.0) as u8;
    f32 = |v: f64| v as f32;
    isize = |v: f64| v as isize;
    Offset = |v: f64| v.max(0.0) as usize as Offset;
}
trait ToNumber {
    fn to_number(self) -> f64;
}
impl ToNumber for () {
    fn to_number(self) -> f64 {
        0.0
    }
}
impl ToNumber for u32 {
    fn to_number(self) -> f64 {
        self as f64
    }
}
impl ToNumber for u8 {
    fn to_number(self) -> f64 {
        self as f64
    }
}

macro_rules! functions {
    (
        simple { $($name:ident = $symbol:literal ($($arg:ident: $ty:ident),*) $(-> $ret:ident)?;)* }
        other { $($oname:ident = $osymbol:literal ($($oty:ty),*) $(-> $oret:ty)?;)* }
    ) => {
        pub struct Gl {
            $(pub $name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
            $(pub $oname: unsafe extern "C" fn($($oty),*) $(-> $oret)?,)*
        }
        impl Gl {
            pub fn load(find: impl Fn(&str) -> *const c_void) -> Result<Self, String> {
                let find = |name: &str| match find(name) {
                    f if f.is_null() => Err(format!("the driver has no {name}")),
                    f => Ok(f),
                };
                // SAFETY: the types are those of OpenGL ES 3.0
                unsafe {
                    Ok(Self {
                        $($name: std::mem::transmute::<*const c_void, unsafe extern "C" fn($($ty),*) $(-> $ret)?>(find($symbol)?),)*
                        $($oname: std::mem::transmute::<*const c_void, unsafe extern "C" fn($($oty),*) $(-> $oret)?>(find($osymbol)?),)*
                    })
                }
            }
        }
        /// Name, types of the arguments and whether there is a result, for JavaScript
        pub const SIMPLE: &[(&str, &[&str], bool)] = &[
            $(($symbol, &[$(stringify!($ty)),*], false $(|| !stringify!($ret).is_empty())?),)*
        ];
        const RUN: &[unsafe fn(&Gl, &[f64]) -> f64] = &[
            $({
                #[allow(unused_variables, unused_mut, unused_assignments)]
                unsafe fn run(gl: &Gl, args: &[f64]) -> f64 {
                    let mut at = 0;
                    $(let $arg = <$ty>::from_number(args[at]); at += 1;)*
                    // SAFETY: the caller has made the context current, and JavaScript checks the
                    // calls that could read memory which is not there
                    unsafe { (gl.$name)($($arg),*) }.to_number()
                }
                run
            },)*
        ];
    };
}

functions! {
    simple {
        active_texture = "glActiveTexture" (a: u32);
        attach_shader = "glAttachShader" (a: Obj, b: Obj);
        bind_buffer = "glBindBuffer" (a: u32, b: Obj);
        bind_framebuffer = "glBindFramebuffer" (a: u32, b: Obj);
        bind_renderbuffer = "glBindRenderbuffer" (a: u32, b: Obj);
        bind_texture = "glBindTexture" (a: u32, b: Obj);
        blend_color = "glBlendColor" (a: f32, b: f32, c: f32, d: f32);
        blend_equation = "glBlendEquation" (a: u32);
        blend_equation_separate = "glBlendEquationSeparate" (a: u32, b: u32);
        blend_func = "glBlendFunc" (a: u32, b: u32);
        blend_func_separate = "glBlendFuncSeparate" (a: u32, b: u32, c: u32, d: u32);
        clear = "glClear" (a: u32);
        clear_color = "glClearColor" (a: f32, b: f32, c: f32, d: f32);
        clear_depthf = "glClearDepthf" (a: f32);
        clear_stencil = "glClearStencil" (a: i32);
        color_mask = "glColorMask" (a: u8, b: u8, c: u8, d: u8);
        compile_shader = "glCompileShader" (a: Obj);
        copy_tex_image_2d = "glCopyTexImage2D" (a: u32, b: i32, c: u32, d: i32, e: i32, f: i32, g: i32, h: i32);
        copy_tex_sub_image_2d = "glCopyTexSubImage2D" (a: u32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32);
        cull_face = "glCullFace" (a: u32);
        delete_program = "glDeleteProgram" (a: Obj);
        delete_shader = "glDeleteShader" (a: Obj);
        depth_func = "glDepthFunc" (a: u32);
        depth_mask = "glDepthMask" (a: u8);
        depth_rangef = "glDepthRangef" (a: f32, b: f32);
        detach_shader = "glDetachShader" (a: Obj, b: Obj);
        disable = "glDisable" (a: u32);
        disable_vertex_attrib_array = "glDisableVertexAttribArray" (a: u32);
        draw_arrays = "glDrawArrays" (a: u32, b: i32, c: i32);
        draw_elements = "glDrawElements" (a: u32, b: i32, c: u32, d: Offset);
        enable = "glEnable" (a: u32);
        enable_vertex_attrib_array = "glEnableVertexAttribArray" (a: u32);
        finish = "glFinish" ();
        flush = "glFlush" ();
        framebuffer_renderbuffer = "glFramebufferRenderbuffer" (a: u32, b: u32, c: u32, d: Obj);
        framebuffer_texture_2d = "glFramebufferTexture2D" (a: u32, b: u32, c: u32, d: Obj, e: i32);
        front_face = "glFrontFace" (a: u32);
        generate_mipmap = "glGenerateMipmap" (a: u32);
        hint = "glHint" (a: u32, b: u32);
        line_width = "glLineWidth" (a: f32);
        link_program = "glLinkProgram" (a: Obj);
        polygon_offset = "glPolygonOffset" (a: f32, b: f32);
        renderbuffer_storage = "glRenderbufferStorage" (a: u32, b: u32, c: i32, d: i32);
        sample_coverage = "glSampleCoverage" (a: f32, b: u8);
        scissor = "glScissor" (a: i32, b: i32, c: i32, d: i32);
        stencil_func = "glStencilFunc" (a: u32, b: i32, c: u32);
        stencil_func_separate = "glStencilFuncSeparate" (a: u32, b: u32, c: i32, d: u32);
        stencil_mask = "glStencilMask" (a: u32);
        stencil_mask_separate = "glStencilMaskSeparate" (a: u32, b: u32);
        stencil_op = "glStencilOp" (a: u32, b: u32, c: u32);
        stencil_op_separate = "glStencilOpSeparate" (a: u32, b: u32, c: u32, d: u32);
        tex_parameterf = "glTexParameterf" (a: u32, b: u32, c: f32);
        tex_parameteri = "glTexParameteri" (a: u32, b: u32, c: i32);
        uniform1f = "glUniform1f" (l: Loc, a: f32);
        uniform2f = "glUniform2f" (l: Loc, a: f32, b: f32);
        uniform3f = "glUniform3f" (l: Loc, a: f32, b: f32, c: f32);
        uniform4f = "glUniform4f" (l: Loc, a: f32, b: f32, c: f32, d: f32);
        uniform1i = "glUniform1i" (l: Loc, a: i32);
        uniform2i = "glUniform2i" (l: Loc, a: i32, b: i32);
        uniform3i = "glUniform3i" (l: Loc, a: i32, b: i32, c: i32);
        uniform4i = "glUniform4i" (l: Loc, a: i32, b: i32, c: i32, d: i32);
        uniform1ui = "glUniform1ui" (l: Loc, a: u32);
        uniform2ui = "glUniform2ui" (l: Loc, a: u32, b: u32);
        uniform3ui = "glUniform3ui" (l: Loc, a: u32, b: u32, c: u32);
        uniform4ui = "glUniform4ui" (l: Loc, a: u32, b: u32, c: u32, d: u32);
        use_program = "glUseProgram" (a: Obj);
        validate_program = "glValidateProgram" (a: Obj);
        vertex_attrib1f = "glVertexAttrib1f" (i: u32, a: f32);
        vertex_attrib2f = "glVertexAttrib2f" (i: u32, a: f32, b: f32);
        vertex_attrib3f = "glVertexAttrib3f" (i: u32, a: f32, b: f32, c: f32);
        vertex_attrib4f = "glVertexAttrib4f" (i: u32, a: f32, b: f32, c: f32, d: f32);
        vertex_attrib_i4i = "glVertexAttribI4i" (i: u32, a: i32, b: i32, c: i32, d: i32);
        vertex_attrib_i4ui = "glVertexAttribI4ui" (i: u32, a: u32, b: u32, c: u32, d: u32);
        vertex_attrib_pointer = "glVertexAttribPointer" (a: u32, b: i32, c: u32, d: u8, e: i32, f: Offset);
        vertex_attrib_i_pointer = "glVertexAttribIPointer" (a: u32, b: i32, c: u32, d: i32, e: Offset);
        vertex_attrib_divisor = "glVertexAttribDivisor" (a: u32, b: u32);
        viewport = "glViewport" (a: i32, b: i32, c: i32, d: i32);
        check_framebuffer_status = "glCheckFramebufferStatus" (a: u32) -> u32;
        create_program = "glCreateProgram" () -> u32;
        create_shader = "glCreateShader" (a: u32) -> u32;
        get_error = "glGetError" () -> u32;
        is_enabled = "glIsEnabled" (a: u32) -> u8;

        begin_query = "glBeginQuery" (a: u32, b: Obj);
        begin_transform_feedback = "glBeginTransformFeedback" (a: u32);
        bind_buffer_base = "glBindBufferBase" (a: u32, b: u32, c: Obj);
        bind_buffer_range = "glBindBufferRange" (a: u32, b: u32, c: Obj, d: isize, e: isize);
        bind_sampler = "glBindSampler" (a: u32, b: Obj);
        bind_transform_feedback = "glBindTransformFeedback" (a: u32, b: Obj);
        bind_vertex_array = "glBindVertexArray" (a: Obj);
        blit_framebuffer = "glBlitFramebuffer" (a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: u32, j: u32);
        clear_bufferfi = "glClearBufferfi" (a: u32, b: i32, c: f32, d: i32);
        copy_buffer_sub_data = "glCopyBufferSubData" (a: u32, b: u32, c: isize, d: isize, e: isize);
        copy_tex_sub_image_3d = "glCopyTexSubImage3D" (a: u32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32, i: i32);
        draw_arrays_instanced = "glDrawArraysInstanced" (a: u32, b: i32, c: i32, d: i32);
        draw_elements_instanced = "glDrawElementsInstanced" (a: u32, b: i32, c: u32, d: Offset, e: i32);
        draw_range_elements = "glDrawRangeElements" (a: u32, b: u32, c: u32, d: i32, e: u32, f: Offset);
        end_query = "glEndQuery" (a: u32);
        end_transform_feedback = "glEndTransformFeedback" ();
        framebuffer_texture_layer = "glFramebufferTextureLayer" (a: u32, b: u32, c: Obj, d: i32, e: i32);
        pause_transform_feedback = "glPauseTransformFeedback" ();
        read_buffer = "glReadBuffer" (a: u32);
        renderbuffer_storage_multisample = "glRenderbufferStorageMultisample" (a: u32, b: i32, c: u32, d: i32, e: i32);
        resume_transform_feedback = "glResumeTransformFeedback" ();
        sampler_parameterf = "glSamplerParameterf" (a: Obj, b: u32, c: f32);
        sampler_parameteri = "glSamplerParameteri" (a: Obj, b: u32, c: i32);
        tex_storage_2d = "glTexStorage2D" (a: u32, b: i32, c: u32, d: i32, e: i32);
        tex_storage_3d = "glTexStorage3D" (a: u32, b: i32, c: u32, d: i32, e: i32, f: i32);
        uniform_block_binding = "glUniformBlockBinding" (a: Obj, b: u32, c: u32);
    }
    other {
        bind_attrib_location = "glBindAttribLocation" (u32, u32, *const c_char);
        buffer_data = "glBufferData" (u32, isize, *const c_void, u32);
        buffer_sub_data = "glBufferSubData" (u32, isize, isize, *const c_void);
        clear_bufferfv = "glClearBufferfv" (u32, i32, *const f32);
        clear_bufferiv = "glClearBufferiv" (u32, i32, *const i32);
        clear_bufferuiv = "glClearBufferuiv" (u32, i32, *const u32);
        client_wait_sync = "glClientWaitSync" (*const c_void, u32, u64) -> u32;
        compressed_tex_image_2d = "glCompressedTexImage2D" (u32, i32, u32, i32, i32, i32, i32, *const c_void);
        compressed_tex_image_3d = "glCompressedTexImage3D" (u32, i32, u32, i32, i32, i32, i32, i32, *const c_void);
        compressed_tex_sub_image_2d = "glCompressedTexSubImage2D" (u32, i32, i32, i32, i32, i32, u32, i32, *const c_void);
        compressed_tex_sub_image_3d = "glCompressedTexSubImage3D" (u32, i32, i32, i32, i32, i32, i32, i32, u32, i32, *const c_void);
        delete_buffers = "glDeleteBuffers" (i32, *const u32);
        delete_framebuffers = "glDeleteFramebuffers" (i32, *const u32);
        delete_queries = "glDeleteQueries" (i32, *const u32);
        delete_renderbuffers = "glDeleteRenderbuffers" (i32, *const u32);
        delete_samplers = "glDeleteSamplers" (i32, *const u32);
        delete_sync = "glDeleteSync" (*const c_void);
        delete_textures = "glDeleteTextures" (i32, *const u32);
        delete_transform_feedbacks = "glDeleteTransformFeedbacks" (i32, *const u32);
        delete_vertex_arrays = "glDeleteVertexArrays" (i32, *const u32);
        draw_buffers = "glDrawBuffers" (i32, *const u32);
        fence_sync = "glFenceSync" (u32, u32) -> *const c_void;
        gen_buffers = "glGenBuffers" (i32, *mut u32);
        gen_framebuffers = "glGenFramebuffers" (i32, *mut u32);
        gen_queries = "glGenQueries" (i32, *mut u32);
        gen_renderbuffers = "glGenRenderbuffers" (i32, *mut u32);
        gen_samplers = "glGenSamplers" (i32, *mut u32);
        gen_textures = "glGenTextures" (i32, *mut u32);
        gen_transform_feedbacks = "glGenTransformFeedbacks" (i32, *mut u32);
        gen_vertex_arrays = "glGenVertexArrays" (i32, *mut u32);
        get_active_attrib = "glGetActiveAttrib" (u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
        get_active_uniform = "glGetActiveUniform" (u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
        get_active_uniform_block_name = "glGetActiveUniformBlockName" (u32, u32, i32, *mut i32, *mut c_char);
        get_active_uniform_blockiv = "glGetActiveUniformBlockiv" (u32, u32, u32, *mut i32);
        get_active_uniformsiv = "glGetActiveUniformsiv" (u32, i32, *const u32, u32, *mut i32);
        get_attrib_location = "glGetAttribLocation" (u32, *const c_char) -> i32;
        get_buffer_parameteriv = "glGetBufferParameteriv" (u32, u32, *mut i32);
        get_floatv = "glGetFloatv" (u32, *mut f32);
        get_frag_data_location = "glGetFragDataLocation" (u32, *const c_char) -> i32;
        get_framebuffer_attachment = "glGetFramebufferAttachmentParameteriv" (u32, u32, u32, *mut i32);
        get_integeri_v = "glGetIntegeri_v" (u32, u32, *mut i32);
        get_integerv = "glGetIntegerv" (u32, *mut i32);
        get_internalformativ = "glGetInternalformativ" (u32, u32, u32, i32, *mut i32);
        get_program_info_log = "glGetProgramInfoLog" (u32, i32, *mut i32, *mut c_char);
        get_programiv = "glGetProgramiv" (u32, u32, *mut i32);
        get_query_objectuiv = "glGetQueryObjectuiv" (u32, u32, *mut u32);
        get_renderbuffer_parameteriv = "glGetRenderbufferParameteriv" (u32, u32, *mut i32);
        get_sampler_parameterfv = "glGetSamplerParameterfv" (u32, u32, *mut f32);
        get_shader_info_log = "glGetShaderInfoLog" (u32, i32, *mut i32, *mut c_char);
        get_shader_precision_format = "glGetShaderPrecisionFormat" (u32, u32, *mut i32, *mut i32);
        get_shaderiv = "glGetShaderiv" (u32, u32, *mut i32);
        get_string = "glGetString" (u32) -> *const c_char;
        get_tex_parameterfv = "glGetTexParameterfv" (u32, u32, *mut f32);
        get_transform_feedback_varying = "glGetTransformFeedbackVarying" (u32, u32, i32, *mut i32, *mut i32, *mut u32, *mut c_char);
        get_uniform_block_index = "glGetUniformBlockIndex" (u32, *const c_char) -> u32;
        get_uniform_indices = "glGetUniformIndices" (u32, i32, *const *const c_char, *mut u32);
        get_uniform_location = "glGetUniformLocation" (u32, *const c_char) -> i32;
        get_uniformfv = "glGetUniformfv" (u32, i32, *mut f32);
        get_uniformiv = "glGetUniformiv" (u32, i32, *mut i32);
        get_uniformuiv = "glGetUniformuiv" (u32, i32, *mut u32);
        get_vertex_attrib_pointerv = "glGetVertexAttribPointerv" (u32, u32, *mut *const c_void);
        get_vertex_attribfv = "glGetVertexAttribfv" (u32, u32, *mut f32);
        invalidate_framebuffer = "glInvalidateFramebuffer" (u32, i32, *const u32);
        map_buffer_range = "glMapBufferRange" (u32, isize, isize, u32) -> *const c_void;
        pixel_storei = "glPixelStorei" (u32, i32);
        read_pixels = "glReadPixels" (i32, i32, i32, i32, u32, u32, *mut c_void);
        shader_source = "glShaderSource" (u32, i32, *const *const c_char, *const i32);
        tex_image_2d = "glTexImage2D" (u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
        tex_image_3d = "glTexImage3D" (u32, i32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
        tex_sub_image_2d = "glTexSubImage2D" (u32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
        tex_sub_image_3d = "glTexSubImage3D" (u32, i32, i32, i32, i32, i32, i32, i32, u32, u32, *const c_void);
        transform_feedback_varyings = "glTransformFeedbackVaryings" (u32, i32, *const *const c_char, u32);
        uniform1fv = "glUniform1fv" (i32, i32, *const f32);
        uniform2fv = "glUniform2fv" (i32, i32, *const f32);
        uniform3fv = "glUniform3fv" (i32, i32, *const f32);
        uniform4fv = "glUniform4fv" (i32, i32, *const f32);
        uniform1iv = "glUniform1iv" (i32, i32, *const i32);
        uniform2iv = "glUniform2iv" (i32, i32, *const i32);
        uniform3iv = "glUniform3iv" (i32, i32, *const i32);
        uniform4iv = "glUniform4iv" (i32, i32, *const i32);
        uniform1uiv = "glUniform1uiv" (i32, i32, *const u32);
        uniform2uiv = "glUniform2uiv" (i32, i32, *const u32);
        uniform3uiv = "glUniform3uiv" (i32, i32, *const u32);
        uniform4uiv = "glUniform4uiv" (i32, i32, *const u32);
        uniform_matrix2fv = "glUniformMatrix2fv" (i32, i32, u8, *const f32);
        uniform_matrix3fv = "glUniformMatrix3fv" (i32, i32, u8, *const f32);
        uniform_matrix4fv = "glUniformMatrix4fv" (i32, i32, u8, *const f32);
        uniform_matrix2x3fv = "glUniformMatrix2x3fv" (i32, i32, u8, *const f32);
        uniform_matrix3x2fv = "glUniformMatrix3x2fv" (i32, i32, u8, *const f32);
        uniform_matrix2x4fv = "glUniformMatrix2x4fv" (i32, i32, u8, *const f32);
        uniform_matrix4x2fv = "glUniformMatrix4x2fv" (i32, i32, u8, *const f32);
        uniform_matrix3x4fv = "glUniformMatrix3x4fv" (i32, i32, u8, *const f32);
        uniform_matrix4x3fv = "glUniformMatrix4x3fv" (i32, i32, u8, *const f32);
        unmap_buffer = "glUnmapBuffer" (u32) -> u8;
        wait_sync = "glWaitSync" (*const c_void, u32, u64);
    }
}

/// The calls with a list of numbers follow the simple ones:
/// `[number, location or buffer, transpose or drawbuffer, count of numbers, numbers…]`
const LISTS: usize = 1000;

impl Gl {
    /// Run a list of calls, and return what the last one returned.
    ///
    /// # Safety
    /// The context is current, and `ops` was made by `webgl.js`.
    pub unsafe fn run(&self, ops: &[f64]) -> f64 {
        let mut rest = ops;
        let mut result = 0.0;
        let mut floats: Vec<f32> = Vec::new();
        while let Some((&code, args)) = rest.split_first() {
            let code = code as usize;
            if code < SIMPLE.len() {
                let count = SIMPLE[code].1.len();
                if args.len() < count {
                    break;
                }
                // SAFETY: as the function itself
                result = unsafe { RUN[code](self, &args[..count]) };
                rest = &args[count..];
                continue;
            }
            let &[place, flag, count, ref numbers @ ..] = args else {
                break;
            };
            let count = count as usize;
            if numbers.len() < count {
                break;
            }
            let (numbers, after) = numbers.split_at(count);
            rest = after;
            let place = place as i64 as i32;
            macro_rules! numbers {
                ($ty:ty) => {
                    numbers
                        .iter()
                        .map(|v| <$ty>::from_number(*v))
                        .collect::<Vec<$ty>>()
                };
            }
            macro_rules! vectors {
                ($size:literal, $f:ident, $ty:ty) => {{
                    let v = numbers!($ty);
                    (self.$f)(place, (v.len() / $size) as i32, v.as_ptr())
                }};
            }
            macro_rules! matrices {
                ($size:literal, $f:ident) => {{
                    floats.clear();
                    floats.extend(numbers.iter().map(|v| *v as f32));
                    let count = (floats.len() / $size) as i32;
                    (self.$f)(place, count, (flag != 0.0) as u8, floats.as_ptr())
                }};
            }
            // SAFETY: the counts are those of the lists
            unsafe {
                match code - LISTS {
                    0 => vectors!(1, uniform1fv, f32),
                    1 => vectors!(2, uniform2fv, f32),
                    2 => vectors!(3, uniform3fv, f32),
                    3 => vectors!(4, uniform4fv, f32),
                    4 => vectors!(1, uniform1iv, i32),
                    5 => vectors!(2, uniform2iv, i32),
                    6 => vectors!(3, uniform3iv, i32),
                    7 => vectors!(4, uniform4iv, i32),
                    8 => vectors!(1, uniform1uiv, u32),
                    9 => vectors!(2, uniform2uiv, u32),
                    10 => vectors!(3, uniform3uiv, u32),
                    11 => vectors!(4, uniform4uiv, u32),
                    12 => matrices!(4, uniform_matrix2fv),
                    13 => matrices!(9, uniform_matrix3fv),
                    14 => matrices!(16, uniform_matrix4fv),
                    15 => matrices!(6, uniform_matrix2x3fv),
                    16 => matrices!(6, uniform_matrix3x2fv),
                    17 => matrices!(8, uniform_matrix2x4fv),
                    18 => matrices!(8, uniform_matrix4x2fv),
                    19 => matrices!(12, uniform_matrix3x4fv),
                    20 => matrices!(12, uniform_matrix4x3fv),
                    // `webgl.js` sends four numbers
                    21 if count >= 4 => {
                        (self.clear_bufferfv)(place as u32, flag as i32, numbers!(f32).as_ptr())
                    }
                    22 if count >= 4 => {
                        (self.clear_bufferiv)(place as u32, flag as i32, numbers!(i32).as_ptr())
                    }
                    23 if count >= 4 => {
                        (self.clear_bufferuiv)(place as u32, flag as i32, numbers!(u32).as_ptr())
                    }
                    24 => (self.draw_buffers)(count as i32, numbers!(u32).as_ptr()),
                    25 => (self.invalidate_framebuffer)(
                        place as u32,
                        count as i32,
                        numbers!(u32).as_ptr(),
                    ),
                    _ => break,
                }
            }
        }
        result
    }
}
