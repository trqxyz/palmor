//! Observe and drive an arbitrary Wayland app on a wlroots compositor.
//!
//! Every framework is measured from the outside with the same tool: pixels are
//! read back with wlr-screencopy and input is sent with wlr-virtual-pointer.
//! Commands are read from stdin, one per line; every command prints one line.
//! All timestamps are CLOCK_MONOTONIC nanoseconds.
//!
//! ```text
//! wait_color RRGGBB <min_px> <timeout_ms>   -> "armed", then "t=<ns> change=<ns>" or "timeout"
//! click <x> <y>                             -> "t=<ns>"  (time the press was sent)
//! click_wait <x> <y> <timeout_ms> [row]     -> "latency_ns=<ns>" or "timeout"
//!                                              (only changes from this row of the screen on count)
//! move <x> <y> | scroll <dy>                -> "t=<ns>"
//! record <ms> [scroll_dy scroll_every_ms]   -> "frames=<ns,ns,...>" (times the screen changed)
//! shot <path>                               -> "ok"
//! quit
//! ```

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use rustix::mm::{MapFlags, ProtFlags, mmap};
use rustix::time::{ClockId, clock_gettime};
use std::io::{BufRead, Write};
use std::os::fd::{AsFd, OwnedFd};
use wayland_client::protocol::{
    wl_buffer, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1 as Frame},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 as Manager,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as PointerManager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as VirtualPointer,
};

const BTN_LEFT: u32 = 0x110;

fn now_ns() -> u64 {
    let t = clock_gettime(ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

#[derive(Default)]
struct State {
    spec: Option<(u32, u32, u32, wl_shm::Format)>,
    spec_done: bool,
    ready: Option<u64>,
    failed: bool,
    damaged: bool,
}

struct Shot {
    buffer: wl_buffer::WlBuffer,
    map: *const u8,
    w: usize,
    h: usize,
    stride: usize,
    bgr: bool,
    _fd: OwnedFd,
}

impl Shot {
    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping lives as long as the process and spans stride * h bytes
        unsafe { std::slice::from_raw_parts(self.map, self.stride * self.h) }
    }
    fn count(&self, rgb: [u8; 3]) -> usize {
        let want = if self.bgr {
            [rgb[2], rgb[1], rgb[0]]
        } else {
            rgb
        };
        // Allow a small tolerance: GPU blending and colour management may be off by one or two
        self.bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (0..3).all(|i| p[i].abs_diff(want[i]) <= 3))
            .count()
    }
}

struct Probe {
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    shm: wl_shm::WlShm,
    output: wl_output::WlOutput,
    manager: Manager,
    pointer: VirtualPointer,
    shot: Option<Shot>,
}

impl Probe {
    fn connect() -> Self {
        let conn = Connection::connect_to_env().expect("no wayland compositor");
        let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
        let qh = queue.handle();
        let shm = globals.bind(&qh, 1..=1, ()).unwrap();
        let output = globals.bind(&qh, 1..=1, ()).unwrap();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).unwrap();
        let manager = globals.bind(&qh, 3..=3, ()).expect("no wlr-screencopy");
        let pointers: PointerManager = globals.bind(&qh, 1..=1, ()).expect("no virtual pointer");
        let pointer = pointers.create_virtual_pointer(Some(&seat), &qh, ());
        let mut state = State::default();
        queue.roundtrip(&mut state).unwrap();
        Self {
            queue,
            qh,
            state,
            shm,
            output,
            manager,
            pointer,
            shot: None,
        }
    }

    /// Pump events until `done` or the deadline; false on timeout
    fn pump(&mut self, deadline: u64, done: impl Fn(&State) -> bool) -> bool {
        loop {
            self.queue.dispatch_pending(&mut self.state).unwrap();
            if done(&self.state) {
                return true;
            }
            self.queue.flush().unwrap();
            let now = now_ns();
            if now >= deadline {
                return false;
            }
            let Some(guard) = self.queue.prepare_read() else {
                continue;
            };
            let left = deadline - now;
            let timeout = Timespec {
                tv_sec: (left / 1_000_000_000) as i64,
                tv_nsec: (left % 1_000_000_000) as i64,
            };
            let fd = guard.connection_fd();
            let ready = poll(&mut [PollFd::new(&fd, PollFlags::IN)], Some(&timeout)).unwrap_or(0);
            if ready > 0 {
                let _ = guard.read();
            }
        }
    }

    fn start(&mut self, with_damage: bool) -> Frame {
        self.state = State::default();
        let frame = self.manager.capture_output(0, &self.output, &self.qh, ());
        assert!(
            self.pump(now_ns() + 5_000_000_000, |s| s.spec_done),
            "no buffer spec"
        );
        let (w, h, stride, format) = self.state.spec.unwrap();
        if self.shot.is_none() {
            let size = (stride * h) as usize;
            let fd = memfd_create("wlprobe", MemfdFlags::CLOEXEC).unwrap();
            ftruncate(&fd, size as u64).unwrap();
            // SAFETY: fresh shared mapping of a memfd that we own and never shrink
            let map = unsafe {
                mmap(
                    std::ptr::null_mut(),
                    size,
                    ProtFlags::READ,
                    MapFlags::SHARED,
                    &fd,
                    0,
                )
            }
            .unwrap() as *const u8;
            let pool = self.shm.create_pool(fd.as_fd(), size as i32, &self.qh, ());
            let buffer =
                pool.create_buffer(0, w as i32, h as i32, stride as i32, format, &self.qh, ());
            let bgr = matches!(format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888);
            self.shot = Some(Shot {
                buffer,
                map,
                w: w as usize,
                h: h as usize,
                stride: stride as usize,
                bgr,
                _fd: fd,
            });
        }
        let buffer = &self.shot.as_ref().unwrap().buffer;
        if with_damage {
            frame.copy_with_damage(buffer);
        } else {
            frame.copy(buffer);
        }
        frame
    }

    /// Capture one frame. With damage tracking, blocks until the screen changes.
    fn capture(&mut self, with_damage: bool, deadline: u64) -> Option<u64> {
        let frame = self.start(with_damage);
        self.finish(frame, deadline)
    }

    fn finish(&mut self, frame: Frame, deadline: u64) -> Option<u64> {
        self.pump(deadline, |s| s.ready.is_some() || s.failed);
        frame.destroy();
        let _ = self.queue.flush();
        self.state.ready
    }

    fn move_to(&mut self, x: u32, y: u32) {
        let shot = self.shot.as_ref().unwrap();
        let (w, h) = (shot.w as u32, shot.h as u32);
        self.pointer
            .motion_absolute((now_ns() / 1_000_000) as u32, x, y, w, h);
        self.pointer.frame();
        self.queue.flush().unwrap();
    }

    fn press(&mut self) -> u64 {
        let t = now_ns();
        let ms = (t / 1_000_000) as u32;
        self.pointer
            .button(ms, BTN_LEFT, wl_pointer::ButtonState::Pressed);
        self.pointer.frame();
        self.pointer
            .button(ms + 1, BTN_LEFT, wl_pointer::ButtonState::Released);
        self.pointer.frame();
        self.queue.flush().unwrap();
        t
    }

    fn scroll(&mut self, dy: f64) -> u64 {
        let t = now_ns();
        self.pointer.axis_source(wl_pointer::AxisSource::Wheel);
        self.pointer.axis_discrete(
            (t / 1_000_000) as u32,
            wl_pointer::Axis::VerticalScroll,
            dy,
            if dy > 0.0 { 1 } else { -1 },
        );
        self.pointer.frame();
        self.queue.flush().unwrap();
        t
    }

    fn save(&mut self, path: &str) {
        self.capture(false, now_ns() + 2_000_000_000);
        let shot = self.shot.as_ref().unwrap();
        let mut rgb = Vec::with_capacity(shot.w * shot.h * 3);
        for row in shot.bytes().chunks_exact(shot.stride) {
            for p in row[..shot.w * 4].as_chunks::<4>().0 {
                rgb.extend_from_slice(&if shot.bgr {
                    [p[2], p[1], p[0]]
                } else {
                    [p[0], p[1], p[2]]
                });
            }
        }
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, shot.w as u32, shot.h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgb)
            .unwrap();
    }
}

fn hex(s: &str) -> [u8; 3] {
    let v = u32::from_str_radix(s, 16).unwrap();
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn say(line: impl std::fmt::Display) {
    println!("{line}");
    std::io::stdout().flush().unwrap();
}

fn main() {
    let mut probe = Probe::connect();
    probe.capture(false, now_ns() + 2_000_000_000);
    say("ready");
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let args: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| args[i].parse::<f64>().unwrap();
        match args.first().copied() {
            Some("wait_color") => {
                let (rgb, min, ms) = (hex(args[1]), num(2) as usize, num(3) as u64);
                // Arm the capture before the app is spawned, so that no frame is missed
                probe.capture(false, now_ns() + 2_000_000_000);
                let before = probe.shot.as_ref().unwrap().bytes().to_vec();
                let deadline = now_ns() + ms * 1_000_000;
                let mut frame = probe.start(true);
                probe.queue.flush().unwrap();
                say("armed");
                let mut change = None;
                loop {
                    let Some(t) = probe.finish(frame, deadline) else {
                        say("timeout");
                        break;
                    };
                    let shot = probe.shot.as_ref().unwrap();
                    if change.is_none() && shot.bytes() != before {
                        change = Some(t);
                    }
                    if shot.count(rgb) >= min {
                        say(format!("t={t} change={}", change.unwrap_or(t)));
                        break;
                    }
                    frame = probe.start(true);
                }
            }
            Some("click") => {
                probe.move_to(num(1) as u32, num(2) as u32);
                let t = probe.press();
                say(format!("t={t}"));
            }
            Some("click_wait") => {
                let deadline = now_ns() + num(3) as u64 * 1_000_000;
                let shot = probe.shot.as_ref().unwrap();
                let from = args.get(4).map_or(0, |_| num(4) as usize) * shot.stride;
                let before = shot.bytes()[from..].to_vec();
                let mut frame = probe.start(true);
                let sent = probe.press();
                loop {
                    match probe.finish(frame, deadline) {
                        None => break say("timeout"),
                        Some(t)
                            if t > sent
                                && probe.shot.as_ref().unwrap().bytes()[from..] != before =>
                        {
                            break say(format!("latency_ns={}", t - sent));
                        }
                        Some(_) => frame = probe.start(true),
                    }
                }
            }
            Some("move") => {
                probe.move_to(num(1) as u32, num(2) as u32);
                say(format!("t={}", now_ns()));
            }
            Some("scroll") => {
                let t = probe.scroll(num(1));
                say(format!("t={t}"));
            }
            Some("record") => {
                let end = now_ns() + num(1) as u64 * 1_000_000;
                let scroll = (args.len() > 3).then(|| (num(2), num(3) as u64 * 1_000_000));
                let mut next = now_ns();
                let mut times = Vec::new();
                let mut frame = probe.start(true);
                while now_ns() < end {
                    let mut wake = end;
                    if let Some((dy, every)) = scroll {
                        if now_ns() >= next {
                            probe.scroll(dy);
                            next += every;
                        }
                        wake = wake.min(next);
                    }
                    if probe.pump(wake, |s| s.ready.is_some() || s.failed) {
                        if let Some(t) = probe.state.ready {
                            times.push(t.to_string());
                        }
                        frame.destroy();
                        frame = probe.start(true);
                    }
                }
                frame.destroy();
                say(format!("frames={}", times.join(",")));
            }
            Some("shot") => {
                probe.save(args[1]);
                say("ok");
            }
            Some("quit") | None => break,
            Some(other) => say(format!("error unknown command {other}")),
        }
    }
}

impl Dispatch<Frame, ()> for State {
    fn event(
        s: &mut Self,
        _: &Frame,
        e: frame::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            frame::Event::Buffer {
                format: WEnum::Value(format),
                width,
                height,
                stride,
            } => {
                s.spec = Some((width, height, stride, format));
            }
            frame::Event::BufferDone => s.spec_done = true,
            frame::Event::Damage { .. } => s.damaged = true,
            frame::Event::Ready {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
            } => {
                let secs = ((tv_sec_hi as u64) << 32) | tv_sec_lo as u64;
                s.ready = Some(secs * 1_000_000_000 + tv_nsec as u64);
            }
            frame::Event::Failed => s.failed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_output::WlOutput);
delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore PointerManager);
delegate_noop!(State: ignore VirtualPointer);
