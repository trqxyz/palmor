//! Decoding sound, and the sound card

use crate::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::io::Cursor;
use std::sync::Arc;
use symphonia::core::audio::sample::Sample as _;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::{Time, TimeBase};

pub struct Sound {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    time_base: Option<TimeBase>,
    pub duration: f64,
    buffer: Vec<f32>,
    /// The last sample of the packet before, and the place of the next one between the two
    last: [f32; 2],
    place: f64,
    /// Leave out what is before this time
    skip_to: Option<f64>,
}

impl Sound {
    pub fn open(data: Arc<[u8]>) -> Result<Self, String> {
        let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
        let reader = symphonia::default::get_probe()
            .probe(&Hint::new(), stream, Default::default(), Default::default())
            .map_err(|e| format!("the format is not supported: {e}"))?;
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or("there is no sound in the file")?;
        let params = track.codec_params.as_ref().and_then(|p| p.audio());
        let params = params.ok_or("the sound format is not supported")?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|e| format!("the sound format is not supported: {e}"))?;
        let by_time = track
            .time_base
            .zip(track.duration)
            .and_then(|(base, d)| base.calc_duration(d))
            .map(|t| t.as_secs_f64());
        let by_count = track
            .num_frames
            .zip(params.sample_rate)
            .map(|(count, rate)| count as f64 / f64::from(rate));
        Ok(Self {
            track: track.id,
            time_base: track.time_base,
            duration: by_time.or(by_count).unwrap_or(0.0),
            reader,
            decoder,
            buffer: Vec::new(),
            last: [0.0; 2],
            place: 0.0,
            skip_to: None,
        })
    }

    pub fn seek(&mut self, to: f64) {
        let Some(time) = Time::try_from_secs_f64(to) else {
            return;
        };
        let to_time = SeekTo::Time {
            time,
            track_id: Some(self.track),
        };
        // After a failure the sound goes on from where it is
        let _ = self.reader.seek(SeekMode::Accurate, to_time);
        self.decoder.reset();
        self.last = [0.0; 2];
        self.place = 0.0;
        self.skip_to = Some(to);
    }

    /// The next part, with `rate` samples per second. `None` at the end.
    pub fn next(&mut self, rate: f64) -> Option<Vec<[f32; 2]>> {
        loop {
            let packet = self.reader.next_packet().ok()??;
            if packet.track_id != self.track {
                continue;
            }
            let sound = match self.decoder.decode(&packet) {
                Ok(sound) => sound,
                // A damaged part is left out
                Err(Error::DecodeError(_)) => continue,
                Err(_) => return None,
            };
            let from = f64::from(sound.spec().rate());
            let channels = sound.spec().channels().count().max(1);
            self.buffer.resize(sound.samples_interleaved(), f32::MID);
            sound.copy_to_slice_interleaved(&mut self.buffer);
            let mut samples: Vec<[f32; 2]> = self
                .buffer
                .chunks_exact(channels)
                .map(|c| match c {
                    [one] => [*one, *one],
                    [left, right] => [*left, *right],
                    // The middle goes to both sides
                    [left, right, middle, ..] => {
                        [(left + middle * 0.7) / 1.7, (right + middle * 0.7) / 1.7]
                    }
                    [] => [0.0; 2],
                })
                .collect();
            if let Some(to) = self.skip_to {
                let start = self.time_base.and_then(|b| b.calc_time(packet.pts));
                let before = start.map_or(0.0, |s| (to - s.as_secs_f64()) * from);
                let before = before.clamp(0.0, samples.len() as f64) as usize;
                samples.drain(..before);
                if samples.is_empty() {
                    continue;
                }
                self.skip_to = None;
            }
            return Some(self.resample(&samples, from / rate));
        }
    }

    fn resample(&mut self, samples: &[[f32; 2]], step: f64) -> Vec<[f32; 2]> {
        if step == 1.0 {
            return samples.to_vec();
        }
        let mut out = Vec::with_capacity((samples.len() as f64 / step) as usize + 1);
        // Place 0 is the last sample of the part before
        while self.place < samples.len() as f64 {
            let index = self.place as usize;
            let share = (self.place - index as f64) as f32;
            let a = match index {
                0 => self.last,
                _ => samples[index - 1],
            };
            let b = samples[index];
            out.push([a[0] + (b[0] - a[0]) * share, a[1] + (b[1] - a[1]) * share]);
            self.place += step;
        }
        self.place -= samples.len() as f64;
        self.last = samples.last().copied().unwrap_or(self.last);
        out
    }
}

pub struct Output {
    stream: cpal::Stream,
    pub rate: u32,
    running: bool,
}

impl Output {
    /// `None` if there is no sound card
    pub fn open(shared: &Arc<Shared>) -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        let build = match format {
            SampleFormat::F32 => build::<f32>,
            SampleFormat::I16 => build::<i16>,
            SampleFormat::U16 => build::<u16>,
            SampleFormat::I32 => build::<i32>,
            SampleFormat::U8 => build::<u8>,
            _ => return None,
        };
        let rate = config.sample_rate;
        let stream = build(&device, config, shared.clone())?;
        // Some systems start by themselves
        let _ = stream.pause();
        Some(Self {
            stream,
            rate,
            running: false,
        })
    }

    pub fn run(&mut self, on: bool) {
        if self.running != on {
            self.running = on;
            let _ = match on {
                true => self.stream.play(),
                false => self.stream.pause(),
            };
        }
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<Shared>,
) -> Option<cpal::Stream> {
    let channels = usize::from(config.channels).max(1);
    let rate = f64::from(config.sample_rate);
    let fill = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        let mut s = shared.lock();
        let count = out.len() / channels;
        let on = s.playing && s.seek.is_none();
        let ready = if on { s.samples.len().min(count) } else { 0 };
        let volume = s.volume;
        let mut frames = out.chunks_exact_mut(channels);
        for (frame, sample) in frames.by_ref().take(ready).zip(s.samples.drain(..ready)) {
            match frame {
                [one] => *one = T::from_sample((sample[0] + sample[1]) / 2.0 * volume),
                [left, right, rest @ ..] => {
                    *left = T::from_sample(sample[0] * volume);
                    *right = T::from_sample(sample[1] * volume);
                    rest.fill(T::EQUILIBRIUM);
                }
                [] => {}
            }
        }
        for frame in frames {
            frame.fill(T::EQUILIBRIUM);
        }
        // After the end of the sound the picture may go on
        let counted = if on && s.sound_done { count } else { ready };
        if on {
            let speed = s.rate;
            s.clock.played(counted as f64 / rate, speed);
        }
        drop(s);
        shared.changed.notify_all();
    };
    device.build_output_stream(config, fill, |_| {}, None).ok()
}
