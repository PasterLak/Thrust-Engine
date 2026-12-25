use std::time::{Duration, Instant};
use thrust_audio::{Limits, Listener, Microphone, Output, Sound, Space, TalkerDesc, speech};
use thrust_core::math::vec3;
use thrust_core::{Random, Result};

const LATE: f32 = 0.08;
const JITTER: f32 = 0.05;
const LOSS: f32 = 0.05;

fn main() -> Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    for name in Microphone::names() {
        println!("microphone: {name}");
    }
    let Some(seconds) = words.first().and_then(|word| word.parse::<f32>().ok()) else {
        println!("usage: voice <seconds> [microphone], hears you through a bad line, wear headphones");
        return Ok(());
    };
    let mut microphone = Microphone::start(words.get(1).map(String::as_str), TalkerDesc::default())?;
    let (mouth, ear) = speech()?;
    let limits = Limits {
        sounds: 4,
        voices: 4,
        rays: 0,
    };
    let (mut space, mixer) = Space::new(limits);
    let _output = Output::start(mixer)?;
    space.listener = Listener::default();
    let sound = Sound {
        position: vec3(1.0, 0.0, -1.0),
        ..Sound::default()
    };
    let _speaker = space.stream(Box::new(ear), sound);
    let start = Instant::now();
    let mut random = Random::new(1);
    let mut line = Vec::new();
    let mut bytes = 0;
    while start.elapsed().as_secs_f32() < seconds {
        let now = start.elapsed().as_secs_f32();
        while let Some(packet) = microphone.next_packet() {
            bytes += packet.len();
            if random.unit() >= LOSS {
                line.push((now + LATE + random.unit() * JITTER, packet));
            }
        }
        line.retain(|(due, packet)| *due > now || !mouth.accept(packet));
        space.update(0.01, &());
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "{:.1} kB/s, {} packets hidden, a buffer of {:.0} ms",
        bytes as f32 / seconds / 1000.0,
        mouth.lost(),
        mouth.delay() * 1000.0
    );
    Ok(())
}
