//! Nothing here goes to the sound card

use super::*;
use std::sync::mpsc::{Receiver, channel};

fn open(data: &[u8]) -> (Player, Receiver<()>) {
    let (sender, woken) = channel();
    let wake = move || {
        let _ = sender.send(());
    };
    (Player::open(data.to_vec(), false, wake).unwrap(), woken)
}

const FILM: &[u8] = include_bytes!("../tests/data/film.mp4");
const TONE: &[u8] = include_bytes!("../tests/data/tone.mp3");
const HEVC: &[u8] = include_bytes!("../tests/data/hevc.mp4");

fn wait(woken: &Receiver<()>) {
    woken.recv_timeout(Duration::from_secs(5)).unwrap();
}

#[test]
fn shows_the_first_picture_before_the_start() {
    let (player, woken) = open(FILM);
    wait(&woken);
    let frame = player.take_frame().unwrap();
    assert_eq!((frame.width, frame.height, frame.time), (96, 64, 0.0));
    assert!(frame.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let info = player.info();
    assert!((info.duration - 2.0).abs() < 0.1, "{info:?}");
    assert_eq!((info.width, info.height, info.position), (96, 64, 0.0));
}

#[test]
fn decodes_every_picture() {
    let mut film = Video::open(FILM.into()).ok().unwrap();
    let mut times = Vec::new();
    while let Some(frames) = film.next() {
        times.extend(frames.iter().map(|f| (f.time * 25.0).round() as u32));
    }
    assert_eq!(times, (0..50).collect::<Vec<_>>());
}

#[test]
fn plays_in_order_and_ends() {
    let (player, woken) = open(FILM);
    player.play();
    let start = Instant::now();
    let mut times = Vec::new();
    while !player.info().ended {
        wait(&woken);
        times.extend(player.take_frame().map(|f| f.time));
    }
    assert!(times.is_sorted(), "{times:?}");
    // How many of them are in time depends on the machine, see `decodes_every_picture`
    assert!((times.last().unwrap() - 1.96).abs() < 0.001, "{times:?}");
    let seconds = start.elapsed().as_secs_f64();
    assert!((1.95..2.4).contains(&seconds), "{seconds}");
    assert!(!player.info().playing);
}

#[test]
fn seeks_to_a_picture() {
    let (player, woken) = open(FILM);
    wait(&woken);
    player.take_frame();
    player.seek(1.5);
    assert_eq!(player.info().position, 1.5);
    let frame = loop {
        wait(&woken);
        if let Some(frame) = player.take_frame() {
            break frame;
        }
    };
    assert!((1.46..=1.5).contains(&frame.time), "{}", frame.time);
}

#[test]
fn plays_sound_without_a_picture() {
    let (player, woken) = open(TONE);
    let info = player.info();
    assert!((info.duration - 1.0).abs() < 0.1, "{info:?}");
    assert_eq!(info.width, 0);
    player.set_rate(8.0);
    player.play();
    wait(&woken);
    assert!(player.info().ended);
}

#[test]
fn decodes_the_right_tone() {
    let mut sound = Sound::open(TONE.into()).unwrap();
    let mut samples = Vec::new();
    while let Some(part) = sound.next(48000.0) {
        samples.extend(part);
    }
    assert!((samples.len() as f64 / 48000.0 - 1.0).abs() < 0.1);
    // 440 Hz crosses zero 880 times in a second
    let middle = &samples[12000..36000];
    let crossings = middle
        .windows(2)
        .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0);
    let hertz = crossings.count() as f64 * 2.0;
    assert!((hertz - 440.0).abs() <= 4.0, "{hertz}");
}

#[test]
fn says_what_is_not_supported() {
    let error = |data: &[u8]| Player::open(data.to_vec(), false, || {}).err().unwrap();
    assert!(error(HEVC).contains("H.264"), "{}", error(HEVC));
    assert!(error(b"not a film").contains("not supported"));
}
