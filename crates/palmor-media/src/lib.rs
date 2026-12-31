//! Sound and video for `<audio>` and `<video>`: MP3, AAC, FLAC, Vorbis, WAV, and H.264 in MP4.
//!
//! A player has one thread. It decodes a little ahead, feeds the sound card and wakes the page
//! when the next picture is due. The sound card is the clock; without one it is the system time.

mod sound;
mod video;

use sound::{Output, Sound};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use video::Video;

/// Seconds of sound that are decoded ahead
const AHEAD: f64 = 0.4;
/// Pictures that are decoded ahead. A Full HD picture takes 8 MB.
const FRAMES: usize = 3;

/// A picture, 4 bytes per pixel
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub(crate) time: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub position: f64,
    pub duration: f64,
    /// Zero without a picture
    pub width: u32,
    pub height: u32,
    pub playing: bool,
    pub ended: bool,
}

pub(crate) struct State {
    playing: bool,
    ended: bool,
    closed: bool,
    seek: Option<f64>,
    looping: bool,
    pub(crate) volume: f32,
    pub(crate) rate: f64,
    clock: Clock,
    /// Two channels at the rate of the sound card
    pub(crate) samples: VecDeque<[f32; 2]>,
    /// All sound is in `samples`
    pub(crate) sound_done: bool,
    frames: VecDeque<Frame>,
    video_done: bool,
    /// The next picture for the page
    fresh: Option<Frame>,
}

/// The position in the medium
#[derive(Clone, Copy)]
pub(crate) struct Clock {
    /// The position at `since`
    base: f64,
    since: Option<Instant>,
    /// The time after `since` that can be counted: what the sound card has taken
    limit: f64,
}

impl Clock {
    fn at(position: f64) -> Self {
        Clock {
            base: position,
            since: None,
            limit: f64::INFINITY,
        }
    }
    fn position(&self, rate: f64) -> f64 {
        let past = self.since.map_or(0.0, |s| s.elapsed().as_secs_f64());
        self.base + past.min(self.limit) * rate
    }
    /// The sound card has taken this many seconds
    pub(crate) fn played(&mut self, seconds: f64, rate: f64) {
        // The part before is played completely
        if self.limit.is_finite() {
            self.base += self.limit * rate;
        }
        self.limit = seconds;
        self.since = Some(Instant::now());
    }
}

pub(crate) struct Shared {
    pub(crate) state: Mutex<State>,
    pub(crate) changed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Plays one file. Dropping it stops everything.
pub struct Player {
    shared: Arc<Shared>,
    duration: f64,
    size: (u32, u32),
}

impl Player {
    /// `wake` is called from another thread when there is a new picture or the end is reached.
    /// Without `audible` nothing goes to the sound card.
    pub fn open(
        data: Vec<u8>,
        audible: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let data: Arc<[u8]> = data.into();
        let video = Video::open(data.clone());
        let sound = Sound::open(data);
        let (video, sound) = match (video, sound) {
            // A film without its picture would be a surprise
            (Err(e), _) if e.is_unsupported => return Err(e.message),
            (Err(_), Err(e)) => return Err(e),
            (video, sound) => (video.ok(), sound.ok()),
        };
        let duration = video.as_ref().map_or(0.0, |v| v.duration);
        let duration = duration.max(sound.as_ref().map_or(0.0, |s| s.duration));
        let size = video.as_ref().map_or((0, 0), |v| v.size);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                playing: false,
                ended: false,
                closed: false,
                seek: None,
                looping: false,
                volume: 1.0,
                rate: 1.0,
                clock: Clock::at(0.0),
                samples: VecDeque::new(),
                sound_done: sound.is_none(),
                frames: VecDeque::new(),
                video_done: video.is_none(),
                fresh: None,
            }),
            changed: Condvar::new(),
            wake: Box::new(wake),
        });
        let worker = Worker {
            shared: shared.clone(),
            sound,
            video,
            output: None,
            audible,
            duration,
        };
        std::thread::Builder::new()
            .name("media".into())
            .spawn(move || worker.run())
            .map_err(|e| e.to_string())?;
        Ok(Self {
            shared,
            duration,
            size,
        })
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.shared.lock());
        self.shared.changed.notify_all();
    }

    pub fn play(&self) {
        self.change(|s| {
            if s.ended {
                s.seek = Some(0.0);
                s.ended = false;
            }
            s.playing = true;
        });
    }
    pub fn pause(&self) {
        self.change(|s| s.playing = false);
    }
    pub fn seek(&self, to: f64) {
        let to = to.clamp(0.0, self.duration);
        self.change(|s| {
            s.seek = Some(to);
            s.ended = false;
        });
    }
    /// Between 0 and 1
    pub fn set_volume(&self, volume: f64) {
        self.change(|s| s.volume = volume.clamp(0.0, 1.0) as f32);
    }
    pub fn set_loop(&self, on: bool) {
        self.change(|s| s.looping = on);
    }
    pub fn set_rate(&self, rate: f64) {
        let position = self.info().position;
        self.change(|s| {
            s.rate = rate.clamp(0.1, 8.0);
            // What is decoded ahead has the old speed
            s.seek.get_or_insert(position);
        });
    }

    pub fn info(&self) -> Info {
        let s = self.shared.lock();
        let position = match (s.seek, s.ended) {
            (Some(to), _) => to,
            (None, true) => self.duration,
            _ => s.clock.position(s.rate).min(self.duration),
        };
        Info {
            position,
            duration: self.duration,
            width: self.size.0,
            height: self.size.1,
            playing: s.playing,
            ended: s.ended,
        }
    }

    /// The picture that is due, if the page does not have it yet
    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.lock().fresh.take()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.change(|s| s.closed = true);
    }
}

struct Worker {
    shared: Arc<Shared>,
    sound: Option<Sound>,
    video: Option<Video>,
    output: Option<Output>,
    audible: bool,
    duration: f64,
}

impl Worker {
    fn run(mut self) {
        let shared = self.shared.clone();
        loop {
            let mut s = shared.lock();
            if s.closed {
                return;
            }
            if let Some(to) = s.seek.take() {
                s.clock = Clock::at(to);
                s.samples.clear();
                s.frames.clear();
                s.sound_done = self.sound.is_none();
                s.video_done = self.video.is_none();
                drop(s);
                if let Some(sound) = &mut self.sound {
                    sound.seek(to);
                }
                if let Some(video) = &mut self.video {
                    video.seek(to);
                }
                continue;
            }

            // Pictures that are due. The first one is shown before the start.
            let position = s.clock.position(s.rate);
            let mut woken = false;
            while let Some(frame) = s.frames.front()
                && frame.time <= position + 0.001
            {
                s.fresh = s.frames.pop_front();
                woken = true;
            }
            let at_end = s.sound_done
                && s.video_done
                && s.samples.is_empty()
                && s.frames.is_empty()
                && position >= self.duration - 0.02;
            if s.playing && at_end {
                if s.looping {
                    s.seek = Some(0.0);
                } else {
                    s.playing = false;
                    s.ended = true;
                }
                woken = true;
            }
            if woken {
                drop(s);
                (shared.wake)();
                continue;
            }

            let playing = s.playing;
            let has_card = self.output.is_some();
            if playing && self.audible && !has_card && self.sound.is_some() {
                drop(s);
                self.output = Output::open(&shared);
                self.audible = self.output.is_some();
                continue;
            }
            // Without a sound card the system time runs, and the sound is not needed
            if !has_card && self.sound.is_some() && playing {
                s.sound_done = true;
                s.samples.clear();
            }
            if playing && s.clock.since.is_none() && !(has_card && !s.sound_done) {
                s.clock.since = Some(Instant::now());
            }
            if !playing && s.clock.since.is_some() {
                s.clock = Clock::at(position);
            }

            let rate = self.output.as_ref().map_or(48000, |o| o.rate);
            let need_sound =
                !s.sound_done && has_card && (s.samples.len() as f64) < AHEAD * f64::from(rate);
            let need_frame = !s.video_done && s.frames.len() < FRAMES;
            if !need_sound && !need_frame {
                if let Some(output) = &mut self.output {
                    // The callback needs the lock
                    drop(s);
                    output.run(playing);
                    s = shared.lock();
                    if s.closed || s.seek.is_some() || s.playing != playing {
                        continue;
                    }
                }
                let next = s.frames.front().map(|f| (f.time - position) / s.rate);
                let wait = match playing {
                    true => next.unwrap_or(1.0).clamp(0.001, 0.05),
                    false => 3600.0,
                };
                let wait = Duration::from_secs_f64(wait);
                drop(shared.changed.wait_timeout(s, wait));
                continue;
            }
            let speed = s.rate;
            drop(s);

            if need_frame && let Some(video) = &mut self.video {
                let frames = video.next();
                let mut s = shared.lock();
                if s.seek.is_none() {
                    match frames {
                        Some(frames) => s.frames.extend(frames),
                        None => s.video_done = true,
                    }
                }
            }
            if need_sound && let Some(sound) = &mut self.sound {
                let samples = sound.next(f64::from(rate) / speed);
                let mut s = shared.lock();
                if s.seek.is_none() {
                    match samples {
                        Some(samples) => s.samples.extend(samples),
                        None => s.sound_done = true,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
