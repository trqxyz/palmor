//! H.264 pictures from an MP4 file

use crate::Frame;
use openh264::decoder::{DecodeOptions, DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::{OpenH264API, nal_units};
use re_mp4::{Mp4, StsdBoxContent, TrackKind};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

struct Packet {
    range: std::ops::Range<usize>,
    /// Microseconds
    time: i64,
    is_sync: bool,
}

pub struct Video {
    data: Arc<[u8]>,
    packets: Vec<Packet>,
    next: usize,
    /// Settings that every start of decoding needs
    header: Vec<u8>,
    length_size: usize,
    decoder: Decoder,
    /// The times of the pictures inside of the decoder. They come out in this order.
    times: BinaryHeap<Reverse<i64>>,
    skip_to: Option<i64>,
    flushed: bool,
    pub size: (u32, u32),
    pub duration: f64,
}

pub struct OpenError {
    pub message: String,
    /// There is a picture, but in another format
    pub is_unsupported: bool,
}

const START: [u8; 4] = [0, 0, 0, 1];

fn decoder() -> Result<Decoder, openh264::Error> {
    // Pictures may refer to later ones: let the decoder put them in order
    let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    Decoder::with_api_config(OpenH264API::from_source(), config)
}

impl Video {
    pub fn open(data: Arc<[u8]>) -> Result<Self, OpenError> {
        let error = |is_unsupported| {
            move |message: String| OpenError {
                message,
                is_unsupported,
            }
        };
        let mp4 = Mp4::read_bytes(&data).map_err(|e| error(false)(e.to_string()))?;
        let track = mp4
            .tracks()
            .values()
            .find(|t| t.kind == Some(TrackKind::Video))
            .ok_or_else(|| error(false)("there is no picture".into()))?;
        let StsdBoxContent::Avc1(avc) = &track.trak(&mp4).mdia.minf.stbl.stsd.contents else {
            let codec = track.codec_string(&mp4).unwrap_or_default();
            let message = format!("the video format {codec} is not supported, only H.264 is");
            return Err(error(true)(message));
        };
        let mut header = Vec::new();
        let sets = &avc.avcc.sequence_parameter_sets;
        for unit in sets.iter().chain(&avc.avcc.picture_parameter_sets) {
            header.extend(START);
            header.extend(&unit.bytes);
        }
        let scale = track.timescale.max(1) as f64;
        let time = |t: i64| (t as f64 / scale * 1e6) as i64;
        let packets = track.samples.iter().map(|s| Packet {
            range: s.byte_range(),
            time: time(s.composition_timestamp),
            is_sync: s.is_sync,
        });
        Ok(Self {
            packets: packets.collect(),
            next: 0,
            header,
            length_size: usize::from(avc.avcc.length_size_minus_one & 3) + 1,
            decoder: decoder().map_err(|e| error(true)(e.to_string()))?,
            times: BinaryHeap::new(),
            skip_to: None,
            flushed: false,
            size: (track.width.into(), track.height.into()),
            duration: track.duration as f64 / scale,
            data,
        })
    }

    pub fn seek(&mut self, to: f64) {
        let to = (to * 1e6) as i64;
        let start = self
            .packets
            .iter()
            .rposition(|p| p.is_sync && p.time <= to)
            .unwrap_or(0);
        self.next = start;
        self.times.clear();
        self.flushed = false;
        self.skip_to = Some(to);
        if let Ok(new) = decoder() {
            self.decoder = new;
        }
    }

    /// The pictures that the next packet completes. `None` at the end.
    pub fn next(&mut self) -> Option<Vec<Frame>> {
        let mut out = Vec::new();
        let Some(packet) = self.packets.get(self.next) else {
            if self.flushed {
                return None;
            }
            self.flushed = true;
            for picture in self.decoder.flush_remaining().unwrap_or_default() {
                out.extend(convert(&picture, &mut self.times, &mut self.skip_to, None));
            }
            return Some(out);
        };
        let first = self.next == 0 || self.times.is_empty();
        self.next += 1;
        // The time of the picture after this one, to know which ones a seek leaves out
        let bytes = self.data.get(packet.range.clone())?;
        let mut stream = Vec::with_capacity(bytes.len() + self.header.len() + 16);
        if first || packet.is_sync {
            stream.extend(&self.header);
        }
        let mut rest = bytes;
        while rest.len() > self.length_size {
            let (length, after) = rest.split_at(self.length_size);
            let length = length.iter().fold(0, |sum, b| sum << 8 | usize::from(*b));
            let (unit, after) = after.split_at(length.min(after.len()));
            stream.extend(START);
            stream.extend(unit);
            rest = after;
        }
        self.times.push(Reverse(packet.time));
        let duration = (self.duration * 1e6) as i64 / self.packets.len().max(1) as i64;
        for unit in nal_units(&stream) {
            let options = DecodeOptions::new().flush_after_decode(Flush::NoFlush);
            // A damaged picture is left out
            if let Ok(Some(picture)) = self.decoder.decode_with_options(unit, options) {
                let length = Some(duration);
                out.extend(convert(
                    &picture,
                    &mut self.times,
                    &mut self.skip_to,
                    length,
                ));
            }
        }
        Some(out)
    }
}

fn convert(
    picture: &DecodedYUV,
    times: &mut BinaryHeap<Reverse<i64>>,
    skip_to: &mut Option<i64>,
    length: Option<i64>,
) -> Option<Frame> {
    let Reverse(time) = times.pop()?;
    if let Some(to) = *skip_to {
        // Before the wanted time, and not the last one
        if length.is_some_and(|length| time + length <= to) {
            return None;
        }
        *skip_to = None;
    }
    let (width, height) = picture.dimensions();
    let mut rgba = vec![0; width * height * 4];
    picture.write_rgba8(&mut rgba);
    Some(Frame {
        width: width as u32,
        height: height as u32,
        rgba: Arc::new(rgba),
        time: time as f64 / 1e6,
    })
}
