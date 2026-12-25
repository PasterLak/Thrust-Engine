#![cfg(feature = "voice")]
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::TAU;
use thrust_audio::{Gate, Stream, Talker, TalkerDesc, VoicePacket, speech};
use thrust_core::Random;

const RATE: f32 = 48_000.0;
const TICK: usize = 480;

struct Watching;

thread_local! {
    static TAKEN: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Watching {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = TAKEN.try_with(|taken| taken.set(taken.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static WATCHING: Watching = Watching;

fn is_spoken(time: f32) -> bool {
    (1.0..3.0).contains(&time) || (4.0..7.0).contains(&time)
}

fn person(random: &mut Random, seconds: f32) -> Vec<f32> {
    let mut phase = 0.0_f32;
    (0..(seconds * RATE) as usize)
        .map(|index| {
            let time = index as f32 / RATE;
            let hiss = (random.unit() - 0.5) * 0.002;
            if !is_spoken(time) {
                return hiss;
            }
            phase = (phase + (130.0 + 20.0 * (time * 3.0).sin()) / RATE).fract();
            let open = 600.0 + 300.0 * (time * 9.0).sin();
            let sum: f32 = (1..25)
                .map(|tone| {
                    let own = tone as f32 * 130.0;
                    let near = (-((own - open) / 250.0).powi(2)).exp()
                        + 0.4 * (-((own - 2300.0) / 400.0).powi(2)).exp();
                    (phase * tone as f32 * TAU).sin() * (near + 0.02)
                })
                .sum();
            hiss + sum * 0.05 * (0.7 + 0.3 * (time * 25.0).sin())
        })
        .collect()
}

fn loud(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

struct Heard {
    sound: Vec<f32>,
    sent: usize,
    lost: u32,
    delay: f32,
    taken: usize,
}

fn call(desc: TalkerDesc, [loss, jitter]: [f32; 2], out: f32) -> Heard {
    let mut random = Random::new(5);
    let said = person(&mut random, 9.0);
    let (Ok(mut talker), Ok((mouth, mut ear))) = (Talker::new(desc), speech()) else {
        panic!("no codec");
    };
    let mut air: Vec<(f32, VoicePacket)> = Vec::new();
    let (mut sound, mut sent, mut taken) = (Vec::new(), 0, 0);
    let mut block = vec![0.0; (out / 100.0) as usize];
    for (tick, samples) in said.as_chunks::<TICK>().0.iter().enumerate() {
        let now = tick as f32 * 0.01;
        let send = |packet: VoicePacket| {
            sent += packet.len();
            if random.unit() >= loss {
                air.push((now + 0.05 + random.unit() * jitter, packet));
            }
        };
        assert!(talker.hear(samples, RATE, send).is_ok());
        air.retain(|(due, packet)| {
            let is_due = *due <= now;
            if is_due {
                assert!(mouth.accept(packet));
            }
            !is_due
        });
        let before = TAKEN.get();
        assert!(ear.fill(&mut block, out));
        taken += TAKEN.get() - before;
        sound.extend_from_slice(&block);
    }
    Heard {
        sound,
        sent,
        lost: mouth.lost(),
        delay: mouth.delay(),
        taken,
    }
}

fn holes(heard: &Heard, out: f32, late: f32) -> [f32; 2] {
    let size = (out * 0.02) as usize;
    let (mut quiet, mut spoken, mut stray, mut still) = (0, 0, 0, 0);
    for (index, part) in heard.sound.chunks_exact(size).enumerate() {
        let time = index as f32 * 0.02;
        let edges = [time - late - 0.1, time - 0.05];
        if edges.iter().all(|edge| is_spoken(*edge)) {
            spoken += 1;
            quiet += usize::from(loud(part) < 0.01);
        } else if !is_spoken(time) && !is_spoken(time - 0.9) {
            still += 1;
            stray += usize::from(loud(part) > 0.002);
        }
    }
    [quiet as f32 / spoken as f32, stray as f32 / still as f32]
}

#[test]
fn a_clean_line_carries_speech_and_no_silence() {
    for out in [48_000.0, 44_100.0] {
        let heard = call(TalkerDesc::default(), [0.0; 2], out);
        let [quiet, stray] = holes(&heard, out, 0.2);
        assert!(quiet == 0.0 && stray == 0.0, "{quiet} {stray}");
        assert_eq!((heard.lost, heard.taken), (0, 0));
        assert!((8_000..24_000).contains(&heard.sent), "{}", heard.sent);
        let first = heard.sound.iter().position(|sample| sample.abs() > 0.02).unwrap();
        let late = first as f32 / out - 1.0;
        assert!((0.05..0.16).contains(&late), "{late}");
        let middle = loud(&heard.sound[(out * 5.5) as usize..(out * 6.5) as usize]);
        assert!((0.05..0.2).contains(&middle), "{middle}");
    }
}

#[test]
fn a_bad_line_is_hidden_from_the_ear() {
    let heard = call(TalkerDesc::default(), [0.1, 0.06], RATE);
    let [quiet, stray] = holes(&heard, RATE, 0.3);
    assert!(quiet < 0.03 && stray < 0.05, "{quiet} {stray}");
    assert!(heard.lost > 10, "{}", heard.lost);
    assert!(heard.taken <= heard.lost as usize * 6, "{}", heard.taken);
    assert!(heard.delay <= 0.12, "{}", heard.delay);
    let worst = call(TalkerDesc::default(), [0.3, 0.15], RATE);
    let [quiet, _] = holes(&worst, RATE, 0.4);
    assert!(quiet < 0.12, "{quiet}");
}

#[test]
fn a_closed_gate_sends_nothing_and_an_open_one_everything() {
    let sent = |gate| {
        let desc = TalkerDesc {
            gate,
            ..TalkerDesc::default()
        };
        call(desc, [0.0; 2], RATE).sent
    };
    let [closed, voice, open] = [Gate::Closed, Gate::Voice, Gate::Open].map(sent);
    assert!(closed == 0 && voice < open, "{closed} {voice} {open}");
}

#[test]
fn a_steady_fan_does_not_keep_the_gate_open() {
    let mut random = Random::new(2);
    let mut talker = Talker::new(TalkerDesc::default()).unwrap();
    let mut packets = 0;
    for second in 0..20 {
        let fan: Vec<f32> = (0..48_000).map(|_| (random.unit() - 0.5) * 0.06).collect();
        let count = |_| packets += usize::from(second >= 10);
        talker.hear(&fan, RATE, count).unwrap();
    }
    assert_eq!(packets, 0);
}

#[test]
fn hostile_packets_are_only_noise() {
    let mut random = Random::new(8);
    let (mouth, mut ear) = speech().unwrap();
    assert!(!mouth.accept(&[]) && !mouth.accept(&[0; 3]) && !mouth.accept(&[0; 4000]));
    let mut block = [0.0; TICK];
    for _ in 0..20_000 {
        let length = 4 + random.index(200);
        let bytes: Vec<u8> = (0..length).map(|_| random.next_u64() as u8).collect();
        let _ = mouth.accept(&bytes);
        assert!(ear.fill(&mut block, RATE));
        assert!(
            block
                .iter()
                .all(|sample| sample.is_finite() && sample.abs() < 1.5)
        );
    }
}
