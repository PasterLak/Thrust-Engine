#![cfg(feature = "music")]
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use thrust_audio::{Band, Change, Clip, Frame, Music, Song, Source, Track};
use thrust_core::Result;

const RATE: f32 = 48_000.0;
const OGG: &[u8] = include_bytes!("music/tone.ogg");
const MP3: &[u8] = include_bytes!("music/tone.mp3");
const FLAC: &[u8] = include_bytes!("music/tone.flac");
const MARKED: &[u8] = include_bytes!("music/marked.ogg");

static TOUCHED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static LISTENS: Cell<bool> = const { Cell::new(false) };
}

struct Watching;

fn touch() {
    if LISTENS.try_with(Cell::get).unwrap_or(false) {
        TOUCHED.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        touch();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        touch();
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Watching = Watching;

fn hear(band: &mut Band, seconds: f32) -> Vec<f32> {
    let mut heard = vec![[0.0; 2]; (seconds * RATE) as usize];
    for part in heard.chunks_mut(4096) {
        std::thread::sleep(Duration::from_millis(8));
        LISTENS.set(true);
        for block in part.chunks_mut(441) {
            band.fill(block, RATE);
        }
        LISTENS.set(false);
    }
    heard.into_iter().map(|frame: Frame| frame[0]).collect()
}

fn start(band: &mut Band) -> Vec<f32> {
    loop {
        let heard = hear(band, 0.02);
        if let Some(first) = heard.iter().position(|sample| *sample != 0.0) {
            return heard[first..].to_vec();
        }
    }
}

fn off(samples: &[f32], period: f32) -> f32 {
    let away = |samples: &[f32], shift: f32| {
        let away = samples.iter().enumerate().map(|(index, sample)| {
            let place = (f64::from(shift) + index as f64).rem_euclid(f64::from(period)) as f32;
            (sample - 0.5 * (TAU * place / period).sin()).abs()
        });
        away.fold(0.0, f32::max)
    };
    let shifts = (0..(period * 10.0) as usize).map(|shift| shift as f32 * 0.1);
    let scored = shifts.map(|shift| (away(&samples[..500], shift), shift));
    let best = scored.min_by(|a, b| a.0.total_cmp(&b.0));
    away(samples, best.map_or(0.0, |(_, shift)| shift))
}

fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, sample| most.max(sample.abs()))
}

#[test]
fn files_keep_their_length_and_sound() -> Result<()> {
    for (bytes, frames) in [(OGG, 96_000), (MP3, 96_000), (FLAC, 24_000)] {
        let track = Track::open(bytes)?;
        assert_eq!((track.rate(), track.frames()), (48_000, Some(frames)));
        let clip = Clip::decode(bytes)?;
        assert_eq!(clip.samples().len() as u64, frames);
        let middle = &clip.samples()[1000..clip.samples().len() - 1000];
        assert!(off(middle, 100.0) < 0.04, "{}", off(middle, 100.0));
    }
    assert!(Track::open(&b"nothing to hear"[..]).is_err());
    assert!(Track::open(&OGG[..200]).is_err());
    Ok(())
}

#[test]
fn a_loop_cannot_be_heard() -> Result<()> {
    for (bytes, points) in [
        (OGG, [20_000, 90_000]),
        (MP3, [20_000, 90_000]),
        (FLAC, [200, 23_900]),
    ] {
        let (mut music, mut band) = Music::new()?;
        let track = Track::open(bytes)?.with_loop(points[0], points[1]);
        music.play(&Song::new(track), Change::default())?;
        let mut heard = start(&mut band);
        heard.extend(hear(&mut band, 5.0));
        let away = off(&heard[1000..], 100.0);
        assert!(away < 0.04 && music.gaps() == 0, "{away} {}", music.gaps());
        assert!(music.seconds() > 5.0 && music.playing());
    }
    Ok(())
}

#[test]
fn marks_in_a_file_are_loop_points_and_the_rate_is_fitted() -> Result<()> {
    let track = Track::open(MARKED)?;
    assert_eq!(track.loop_points(), Some([10_000, 60_000]));
    let (mut music, mut band) = Music::new()?;
    music.play(&Song::new(track), Change::default())?;
    let mut heard = start(&mut band);
    heard.extend(hear(&mut band, 3.0));
    let away = off(&heard[1000..], RATE / 441.0);
    assert!(away < 0.04, "{away}");
    Ok(())
}

#[test]
fn a_change_waits_for_the_bar() -> Result<()> {
    let (mut music, mut band) = Music::new()?;
    let track = Track::open(OGG)?;
    let mut song = Song::new(track.clone());
    (song.bar, song.volume) = (0.25, 0.1);
    music.play(&song, Change::default())?;
    let mut heard = start(&mut band);
    heard.extend(hear(&mut band, 0.4));
    let next = Song::new(track);
    let change = Change {
        fade: 0.0,
        at_bar: true,
    };
    music.play(&next, change)?;
    heard.extend(hear(&mut band, 0.6));
    let first = heard.iter().position(|sample| sample.abs() > 0.1).unwrap_or(0);
    let bar = 12_000;
    assert!((1..=20).contains(&(first % bar)), "{first}");
    assert!(first > bar && loudest(&heard[..first - 20]) < 0.06);
    Ok(())
}

#[test]
fn songs_cross_layers_glide_and_music_steps_back() -> Result<()> {
    let (mut music, mut band) = Music::new()?;
    let track = Track::open(OGG)?;
    let song = Song::layered(vec![track.clone(), track.clone()]);
    music.play(&song, Change::default())?;
    start(&mut band);
    music.set_layer(1, 0.0, 0.2);
    let both = loudest(&hear(&mut band, 0.01));
    let one = loudest(&hear(&mut band, 0.5)[18_000..]);
    assert!(both > 0.9 && (one - 0.5).abs() < 0.02, "{both} {one}");
    music.duck(0.3);
    let quiet = loudest(&hear(&mut band, 0.6)[24_000..]);
    assert!((quiet - 0.15).abs() < 0.02, "{quiet}");
    music.duck(1.0);
    hear(&mut band, 2.0);
    let change = Change {
        fade: 0.5,
        at_bar: false,
    };
    let mut once = Song::new(track);
    once.looped = false;
    music.play(&once, change)?;
    let crossed = hear(&mut band, 1.0);
    let steps = crossed
        .windows(3)
        .map(|near| (near[0] - 2.0 * near[1] + near[2]).abs());
    assert!(steps.fold(0.0, f32::max) < 0.01);
    assert!(loudest(&crossed) < 0.8 && loudest(&crossed[40_000..]) > 0.4);
    assert!(music.playing());
    hear(&mut band, 1.5);
    music.update();
    assert!(!music.playing() && loudest(&hear(&mut band, 0.1)) == 0.0);
    assert_eq!(TOUCHED.load(Ordering::Relaxed), 0);
    Ok(())
}

#[test]
fn a_pause_keeps_the_place() -> Result<()> {
    let (mut music, mut band) = Music::new()?;
    music.play(&Song::new(Track::open(OGG)?), Change::default())?;
    start(&mut band);
    music.pause(true);
    hear(&mut band, 0.5);
    let before = music.seconds();
    assert_eq!(loudest(&hear(&mut band, 0.5)), 0.0);
    assert_eq!(music.seconds(), before);
    music.pause(false);
    assert!(loudest(&hear(&mut band, 0.5)) > 0.45);
    music.stop(0.1);
    hear(&mut band, 0.3);
    assert!(loudest(&hear(&mut band, 0.1)) == 0.0 && !music.playing());
    Ok(())
}
