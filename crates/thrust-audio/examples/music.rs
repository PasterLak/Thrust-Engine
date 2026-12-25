use std::sync::Arc;
use std::time::{Duration, Instant};
use thrust_audio::{Change, Clip, Music, Output, Song, Source, Track};
use thrust_core::{Error, Result};

const RATE: f32 = 48_000.0;
const SECONDS: usize = 20;
const TONES: [(&str, &[u8]); 3] = [
    ("Vorbis", include_bytes!("../tests/music/tone.ogg")),
    ("MP3", include_bytes!("../tests/music/tone.mp3")),
    ("FLAC", include_bytes!("../tests/music/tone.flac")),
];

fn measure() -> Result<()> {
    for (name, bytes) in TONES {
        let start = Instant::now();
        let mut seconds = 0.0;
        for _ in 0..50 {
            seconds += Clip::decode(bytes)?.seconds();
        }
        let cost = start.elapsed().as_secs_f32() * 1e3 / seconds;
        println!("decode {name}, one channel: {cost:.2} ms per second of sound");
    }
    let track = Track::open(TONES[0].1)?;
    for layers in [1, 4, 8] {
        let (mut music, mut band) = Music::new()?;
        music.play(&Song::layered(vec![track.clone(); layers]), Change::default())?;
        let mut block = [[0.0; 2]; 480];
        let mut spent = Duration::ZERO;
        for turn in 0..SECONDS * 100 {
            if turn % 16 == 0 {
                std::thread::sleep(Duration::from_millis(20));
            }
            let start = Instant::now();
            band.fill(&mut block, RATE);
            spent += start.elapsed();
        }
        let cost = spent.as_secs_f32() * 1e3 / SECONDS as f32;
        let gaps = music.gaps();
        println!("{layers} layers in the audio thread: {cost:.2} ms per second of sound, {gaps} gaps");
    }
    Ok(())
}

fn listen(path: &str) -> Result<()> {
    let bytes: Arc<[u8]> = std::fs::read(path)
        .map_err(Error::wrap("music.read", path))?
        .into();
    let track = Track::open(bytes)?;
    let (rate, frames, points) = (track.rate(), track.frames(), track.loop_points());
    println!("{rate} Hz, {frames:?} frames, loop {points:?}");
    let (mut music, band) = Music::new()?;
    let _output = Output::start(band)?;
    music.play(&Song::new(track), Change::default())?;
    while music.playing() {
        std::thread::sleep(Duration::from_millis(50));
        music.update();
    }
    Ok(())
}

fn main() -> Result<()> {
    match std::env::args().nth(1) {
        Some(path) => listen(&path),
        None => measure(),
    }
}
