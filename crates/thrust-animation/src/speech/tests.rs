use super::*;
use crate::Pose;

const RATE: f32 = 48_000.0;

struct Voice {
    samples: Vec<f32>,
    pitch: f32,
    throat: f32,
    seed: u32,
}

impl Voice {
    fn noise(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    fn say(&mut self, formants: [f32; 3], seconds: f32) -> &mut Self {
        let count = (seconds * RATE) as usize;
        let mut wave: Vec<f32> = Vec::with_capacity(count);
        let (mut phase, mut slow) = (0.0f32, 0.0);
        for _ in 0..count {
            phase += self.pitch / RATE;
            let pulse = if phase >= 1.0 { 1.0 } else { 0.0 };
            phase = phase.fract();
            slow += (pulse - slow) * 0.06;
            wave.push(slow + self.noise() * 1e-4);
        }
        for formant in formants.iter().copied().chain([3700.0]) {
            let formant = formant * self.throat;
            let shrink = (-std::f32::consts::PI * (70.0 + formant * 0.03) / RATE).exp();
            let turn = 2.0 * shrink * (std::f32::consts::TAU * formant / RATE).cos();
            let gain = 1.0 - turn + shrink * shrink;
            let mut past = [0.0; 2];
            for one in &mut wave {
                *one = *one * gain + turn * past[0] - shrink * shrink * past[1];
                past = [*one, past[0]];
            }
        }
        self.add(&wave, 0.12)
    }

    fn hiss(&mut self, seconds: f32) -> &mut Self {
        let mut past = [0.0; 2];
        let wave: Vec<f32> = (0..(seconds * RATE) as usize)
            .map(|_| {
                let own = self.noise();
                let sharp = own - 2.0 * past[0] + past[1];
                past = [own, past[0]];
                sharp
            })
            .collect();
        self.add(&wave, 0.05)
    }

    fn rest(&mut self, seconds: f32) -> &mut Self {
        self.samples.extend((0..(seconds * RATE) as usize).map(|_| 0.0));
        self
    }

    fn add(&mut self, wave: &[f32], level: f32) -> &mut Self {
        let own = (wave.iter().map(|one| one * one).sum::<f32>() / wave.len() as f32).sqrt();
        self.samples.extend(wave.iter().map(|one| one * level / own));
        self
    }
}

const A: [f32; 3] = [710.0, 1100.0, 2500.0];
const E: [f32; 3] = [550.0, 1770.0, 2490.0];
const I: [f32; 3] = [280.0, 2250.0, 2890.0];
const O: [f32; 3] = [560.0, 880.0, 2400.0];
const U: [f32; 3] = [310.0, 870.0, 2250.0];

fn voice(pitch: f32, throat: f32) -> Voice {
    Voice {
        samples: Vec::new(),
        pitch,
        throat,
        seed: 7,
    }
}

fn strongest(visemes: Visemes) -> Viseme {
    let best = (0..7).max_by(|a, b| visemes[*a].total_cmp(&visemes[*b]));
    Viseme::ALL[best.unwrap()]
}

#[test]
fn vowels_and_hisses_are_told_apart_for_low_and_high_voices() {
    for (pitch, throat) in [(105.0, 1.0), (125.0, 0.95), (200.0, 1.15), (220.0, 1.18)] {
        let mut voice = voice(pitch, throat);
        for vowel in [A, E, I, O, U] {
            voice.say(vowel, 0.3);
        }
        voice.hiss(0.3);
        let speech = Speech::new(&voice.samples, RATE);
        let heard: Vec<Viseme> = (0..6)
            .map(|part| strongest(speech.at(part as f32 * 0.3 + 0.12)))
            .collect();
        use Viseme::{Hiss, Middle, Narrow, Open, Round, Wide};
        assert_eq!(heard, [Open, Middle, Wide, Round, Narrow, Hiss], "{pitch} Hz");
    }
}

#[test]
fn lips_close_between_syllables_and_rest_in_silence() {
    let mut voice = voice(120.0, 1.0);
    voice.rest(0.5).say(A, 0.25).rest(0.08).say(A, 0.25).rest(0.5);
    let speech = Speech::new(&voice.samples, RATE);
    assert_eq!(speech.at(0.2), [0.0; 7]);
    assert_eq!(speech.at(1.4), [0.0; 7]);
    assert_eq!(strongest(speech.at(0.79 - LEAD)), Viseme::Closed);
    let begins = (0..200)
        .map(|step| step as f32 * 0.01)
        .find(|time| speech.at(*time)[0] > 0.3);
    assert!((begins.unwrap() - 0.5).abs() < 0.06, "{begins:?}");
}

#[test]
fn mouths_with_parts_and_with_visemes_both_speak() {
    let parts = [
        "browInnerUp",
        "jawOpen",
        "mouthPucker",
        "mouthSmile_L",
        "mouthSmile_R",
        "mouthPressLeft",
    ];
    let whole = [
        "Face.viseme_sil",
        "Face.viseme_PP",
        "Face.viseme_aa",
        "Face.viseme_E",
        "Face.viseme_U",
    ];
    let shown = |names: &[&str], viseme: Viseme| {
        let mut pose = Pose::empty();
        pose.morphs = vec![0.0; names.len()];
        let mut visemes = [0.0; 7];
        visemes[viseme as usize] = 1.0;
        Mouth::new(names).unwrap().speak(&mut pose, &visemes, 1.0);
        pose.morphs
    };
    assert_eq!(shown(&parts, Viseme::Wide), [0.0, 0.15, 0.0, 0.3, 0.3, 0.0]);
    assert_eq!(shown(&parts, Viseme::Closed), [0.0, 0.0, 0.0, 0.0, 0.0, 0.4]);
    assert_eq!(shown(&whole, Viseme::Open), [0.0, 0.0, 1.0, 0.0, 0.0]);
    assert!(Mouth::new(&["hat", "smile"]).is_none());
}

#[test]
fn a_recorded_table_becomes_a_clip() {
    let table = "Timecode,BlendShapeCount,JawOpen,EyeBlinkLeft\n0:0:0:1.0,61,0.0,0.5\n0:0:0:2.0,61,1.0,0.0\n";
    let names = ["eyeBlinkLeft", "tongueOut", "jawOpen"];
    let clip = expressions(table, &names, 60.0).unwrap();
    let mut pose = Pose::empty();
    pose.morphs = vec![0.0; 3];
    pose.sample(&clip, 0.5 / 60.0);
    assert_eq!(pose.morphs, [0.25, 0.0, 0.5]);
    assert!(expressions("a,b\n1,2", &names, 60.0).is_err());
    assert!(expressions("jawOpen\nwide", &names, 60.0).is_err());
}

#[test]
#[ignore = "measurement"]
fn cost_of_speech() {
    let mut voice = voice(120.0, 1.0);
    for _ in 0..20 {
        voice.say(A, 0.2).rest(0.05).hiss(0.05).say(E, 0.2);
    }
    let start = std::time::Instant::now();
    let speech = Speech::new(&voice.samples, RATE);
    let spent = start.elapsed().as_secs_f64() * 1e3;
    println!("{spent:.1} ms for {:.1} s of sound", speech.seconds());
}
