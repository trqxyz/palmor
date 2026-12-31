//! OpenGL ES without a window, through the EGL library of the system

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};
use std::rc::Rc;

type Handle = *mut c_void;
type Int = i32;

const NONE: Int = 0x3038;
const EXTENSIONS: Int = 0x3055;
const SURFACE_TYPE: Int = 0x3033;
const PBUFFER_BIT: Int = 1;
const RENDERABLE_TYPE: Int = 0x3040;
const OPENGL_ES3_BIT: Int = 0x40;
const OPENGL_ES_API: u32 = 0x30A0;
const CONTEXT_MAJOR_VERSION: Int = 0x3098;
const ROBUST_ACCESS: Int = 0x30BF;
const PLATFORM_SURFACELESS: u32 = 0x31DD;
const PLATFORM_DEVICE: u32 = 0x313F;

macro_rules! functions {
    ($($name:ident = $symbol:literal ($($arg:ty),*) -> $ret:ty;)*) => {
        struct Functions { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Functions {
            fn load(lib: &libloading::Library) -> Result<Self, String> {
                // SAFETY: the types are those of EGL 1.4
                Ok(Self { $($name: *unsafe { lib.get($symbol) }.map_err(|e| e.to_string())?,)* })
            }
        }
    };
}
functions! {
    get_display = b"eglGetDisplay\0" (Handle) -> Handle;
    initialize = b"eglInitialize\0" (Handle, *mut Int, *mut Int) -> u32;
    query_string = b"eglQueryString\0" (Handle, Int) -> *const c_char;
    bind_api = b"eglBindAPI\0" (u32) -> u32;
    choose_config = b"eglChooseConfig\0" (Handle, *const Int, *mut Handle, Int, *mut Int) -> u32;
    create_context = b"eglCreateContext\0" (Handle, Handle, Handle, *const Int) -> Handle;
    destroy_context = b"eglDestroyContext\0" (Handle, Handle) -> u32;
    create_pbuffer = b"eglCreatePbufferSurface\0" (Handle, Handle, *const Int) -> Handle;
    make_current = b"eglMakeCurrent\0" (Handle, Handle, Handle, Handle) -> u32;
    proc_address = b"eglGetProcAddress\0" (*const c_char) -> *const c_void;
}

pub struct Display {
    egl: Functions,
    display: Handle,
    config: Handle,
    /// For drivers that want one, though everything is drawn to framebuffers of our own
    surface: Handle,
    is_robust: bool,
    _library: libloading::Library,
}

impl Display {
    pub fn open() -> Result<Rc<Self>, String> {
        // SAFETY: the EGL library of the system has no unusual constructors
        let library =
            unsafe { libloading::Library::new("libEGL.so.1") }.map_err(|e| e.to_string())?;
        let egl = Functions::load(&library)?;
        // SAFETY: all calls follow the EGL specification, with live handles
        unsafe {
            let client = text((egl.query_string)(null_mut(), EXTENSIONS));
            let mut displays = Vec::new();
            type GetPlatformDisplay = unsafe extern "C" fn(u32, Handle, *const Int) -> Handle;
            let platform = (egl.proc_address)(c"eglGetPlatformDisplayEXT".as_ptr());
            if !platform.is_null() {
                let platform: GetPlatformDisplay = std::mem::transmute(platform);
                if client.contains("EGL_MESA_platform_surfaceless") {
                    displays.push(platform(PLATFORM_SURFACELESS, null_mut(), null()));
                }
                let devices = (egl.proc_address)(c"eglQueryDevicesEXT".as_ptr());
                if client.contains("EGL_EXT_platform_device") && !devices.is_null() {
                    type QueryDevices = unsafe extern "C" fn(Int, *mut Handle, *mut Int) -> u32;
                    let devices: QueryDevices = std::mem::transmute(devices);
                    let (mut list, mut count) = ([null_mut(); 8], 0);
                    if devices(8, list.as_mut_ptr(), &mut count) != 0 {
                        for device in list.iter().take(count.max(0) as usize) {
                            displays.push(platform(PLATFORM_DEVICE, *device, null()));
                        }
                    }
                }
            }
            displays.push((egl.get_display)(null_mut()));

            for display in displays {
                if display.is_null() || (egl.initialize)(display, null_mut(), null_mut()) == 0 {
                    continue;
                }
                let extensions = text((egl.query_string)(display, EXTENSIONS));
                (egl.bind_api)(OPENGL_ES_API);
                let wanted = [
                    SURFACE_TYPE,
                    PBUFFER_BIT,
                    RENDERABLE_TYPE,
                    OPENGL_ES3_BIT,
                    NONE,
                ];
                let (mut config, mut count) = (null_mut(), 0);
                let found =
                    (egl.choose_config)(display, wanted.as_ptr(), &mut config, 1, &mut count);
                if found == 0 || count == 0 {
                    continue;
                }
                let surface = match extensions.contains("EGL_KHR_surfaceless_context") {
                    true => null_mut(),
                    false => {
                        (egl.create_pbuffer)(display, config, [0x3057, 1, 0x3056, 1, NONE].as_ptr())
                    }
                };
                return Ok(Rc::new(Self {
                    egl,
                    display,
                    config,
                    surface,
                    is_robust: extensions.contains("EGL_EXT_create_context_robustness"),
                    _library: library,
                }));
            }
        }
        Err("this system has no OpenGL ES 3".into())
    }
}

unsafe fn text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: EGL and GL return strings that end with a zero
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

pub struct Context {
    display: Rc<Display>,
    context: Handle,
}

impl Context {
    pub fn new(display: &Rc<Display>) -> Result<Self, String> {
        let robust = [CONTEXT_MAJOR_VERSION, 3, ROBUST_ACCESS, 1, NONE];
        let plain = [CONTEXT_MAJOR_VERSION, 3, NONE];
        let create = |attributes: &[Int]| {
            // SAFETY: the display and its config are alive, the list ends with NONE
            unsafe {
                (display.egl.bind_api)(OPENGL_ES_API);
                (display.egl.create_context)(
                    display.display,
                    display.config,
                    null_mut(),
                    attributes.as_ptr(),
                )
            }
        };
        let mut context = null_mut();
        if display.is_robust {
            context = create(&robust);
        }
        if context.is_null() {
            context = create(&plain);
        }
        if context.is_null() {
            return Err("the driver made no OpenGL ES 3 context".into());
        }
        Ok(Self {
            display: display.clone(),
            context,
        })
    }

    pub fn make_current(&self) -> bool {
        let d = &self.display;
        // SAFETY: the handles are alive
        unsafe { (d.egl.make_current)(d.display, d.surface, d.surface, self.context) != 0 }
    }

    pub fn function(&self, name: &str) -> *const c_void {
        let name = CString::new(name).unwrap_or_default();
        // SAFETY: the name ends with a zero
        unsafe { (self.display.egl.proc_address)(name.as_ptr()) }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let d = &self.display;
        // SAFETY: the handles are alive, and nothing uses the context afterwards
        unsafe {
            (d.egl.make_current)(d.display, null_mut(), null_mut(), null_mut());
            (d.egl.destroy_context)(d.display, self.context);
        }
    }
}
