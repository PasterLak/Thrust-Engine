use super::bank::{Bank, Knobs, LANES, Sides};
use super::ear::{Ears, SOUND_SPEED, Shape};
use super::link::{Bounce, Cue, End, Packet};
use super::tank::Tank;
use super::tape::Tape;
use super::taps::Taps;
use super::{BLOCK, Limits, Room, TAPS};
use crate::{Frame, Source};
use thrust_core::math::{Vec3, Vec4};

const FAINTEST: f32 = 1e-4;
const HOLD: f32 = 1.3;
const KNEE: f32 = 0.8;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Playing,
    Leaving,
    Flushing,
}

struct Track {
    tape: Option<Tape>,
    cue: Cue,
    wait: f32,
    lane: Option<usize>,
    chosen: bool,
    done: bool,
}

#[derive(Clone, Copy)]
struct Lane {
    phase: Phase,
    track: usize,
    way: Vec3,
    octave: f32,
    speed: f32,
    knobs: Knobs,
}

#[derive(Clone, Copy, Default)]
struct Pulls {
    way: f32,
    gain: f32,
    octave: f32,
    speed: f32,
    room: f32,
}

pub struct Mixer {
    link: End,
    tracks: Vec<Track>,
    lanes: Vec<Lane>,
    banks: Vec<Bank>,
    ranks: Vec<(f32, usize)>,
    voices: usize,
    ears: Ears,
    tank: Tank,
    taps: Taps,
    room: Room,
    wanted: Room,
    bounces: [Bounce; TAPS],
    aims: [Bounce; TAPS],
    volume: [f32; 2],
    pulls: Pulls,
    rate: f32,
    changed: bool,
    under: Option<Box<dyn Source>>,
    block: [Frame; BLOCK],
    used: usize,
}

impl Mixer {
    pub(super) fn new(link: End, limits: Limits) -> Self {
        let banks = limits.voices.div_ceil(LANES);
        let idle = Lane {
            phase: Phase::Idle,
            track: 0,
            way: Vec3::ZERO,
            octave: 0.0,
            speed: 0.0,
            knobs: Knobs::default(),
        };
        let silent = || Track {
            tape: None,
            cue: Cue::default(),
            wait: 0.0,
            lane: None,
            chosen: false,
            done: false,
        };
        Self {
            link,
            tracks: std::iter::repeat_with(silent).take(limits.sounds).collect(),
            lanes: vec![idle; banks * LANES],
            banks: std::iter::repeat_with(Bank::new).take(banks).collect(),
            ranks: Vec::with_capacity(limits.sounds),
            voices: limits.voices,
            ears: Ears::new(),
            tank: Tank::new(),
            taps: Taps::new(),
            room: Room::OUTSIDE,
            wanted: Room::OUTSIDE,
            bounces: [Bounce::default(); TAPS],
            aims: [Bounce::default(); TAPS],
            volume: [1.0; 2],
            pulls: Pulls::default(),
            rate: 0.0,
            changed: false,
            under: None,
            block: [[0.0; 2]; BLOCK],
            used: BLOCK,
        }
    }

    pub fn under(mut self, source: impl Source) -> Self {
        self.under = Some(Box::new(source));
        self
    }

    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.tracks.capacity() * size_of::<Track>()
            + self.lanes.capacity() * size_of::<Lane>()
            + self.banks.capacity() * size_of::<Bank>()
            + self.ranks.capacity() * size_of::<(f32, usize)>()
            + self.tank.bytes()
            + self.taps.bytes()
    }

    fn receive(&mut self) {
        while let Ok(mut packet) = self.link.from.try_recv() {
            for start in packet.starts.drain(..) {
                let track = &mut self.tracks[start.slot];
                track.tape = Some(start.tape);
                track.wait = start.wait;
                track.done = false;
            }
            self.accept(&packet);
            for (slot, track) in self.tracks.iter_mut().enumerate() {
                if track.done
                    && let Some(tape) = track.tape.take()
                {
                    packet.spent.push((slot, tape));
                }
            }
            packet.heard = self
                .lanes
                .iter()
                .filter(|lane| lane.phase == Phase::Playing)
                .count();
            let _ = self.link.to.try_send(packet);
            self.changed = true;
        }
    }

    fn accept(&mut self, packet: &Packet) {
        for (track, cue) in self.tracks.iter_mut().zip(&packet.cues) {
            track.cue = *cue;
        }
        self.wanted = packet.room;
        self.aims = packet.bounces;
        self.volume[1] = packet.volume;
    }

    fn tune(&mut self, rate: f32) {
        let pull = |seconds: f32| 1.0 - (-(BLOCK as f32) / (rate * seconds)).exp();
        self.pulls = Pulls {
            way: pull(0.008),
            gain: pull(0.015),
            octave: pull(0.04),
            speed: pull(0.03),
            room: pull(0.25),
        };
        self.rate = rate;
    }

    fn choose(&mut self) {
        self.changed = false;
        self.ranks.clear();
        for (index, track) in self.tracks.iter_mut().enumerate() {
            track.chosen = false;
            if track.tape.is_none() || track.done {
                continue;
            }
            if track.cue.stop {
                track.done = track.lane.is_none();
                continue;
            }
            let hold = if track.lane.is_some() { HOLD } else { 1.0 };
            let score = track.cue.gain.max(track.cue.send * self.wanted.wet) * hold;
            if track.wait <= 0.0 && score > FAINTEST {
                self.ranks.push((score, index));
            }
        }
        if self.ranks.len() > self.voices {
            self.ranks
                .select_nth_unstable_by(self.voices, |a, b| b.0.total_cmp(&a.0));
            self.ranks.truncate(self.voices);
        }
        for (_, index) in &self.ranks {
            self.tracks[*index].chosen = true;
        }
        for lane in &mut self.lanes {
            if lane.phase == Phase::Playing && !self.tracks[lane.track].chosen {
                lane.phase = Phase::Leaving;
            }
        }
        for rank in 0..self.ranks.len() {
            let index = self.ranks[rank].1;
            if self.tracks[index].lane.is_none()
                && let Some(lane) = self.lanes.iter().position(|lane| lane.phase == Phase::Idle)
            {
                self.attach(lane, index);
            }
        }
    }

    fn attach(&mut self, lane: usize, index: usize) {
        let track = &mut self.tracks[index];
        track.lane = Some(lane);
        let cue = track.cue;
        let start = f32::from(track.tape.as_ref().is_some_and(Tape::fresh));
        self.lanes[lane] = Lane {
            phase: Phase::Playing,
            track: index,
            way: cue.way,
            octave: cue.octave,
            speed: cue.speed,
            knobs: knobs(&self.ears, cue.way, cue.gain * start, cue.send * start),
        };
        self.banks[lane / LANES].clear(lane % LANES);
    }

    fn advance(&mut self, index: usize) -> [Knobs; 2] {
        let lane = &mut self.lanes[index];
        let before = lane.knobs;
        let bank = &mut self.banks[index / LANES];
        let input = &mut bank.input[index % LANES];
        if lane.phase == Phase::Idle {
            *input = [0.0; BLOCK];
            return [before; 2];
        }
        let track = &mut self.tracks[lane.track];
        let cue = track.cue;
        let old = lane.speed;
        lane.way += (cue.way - lane.way) * self.pulls.way;
        lane.octave += (cue.octave - lane.octave) * self.pulls.octave;
        lane.speed += (cue.speed - lane.speed) * self.pulls.speed;
        let paces = [old, lane.speed].map(|speed| cue.pace * bent(speed));
        let (mut gain, mut send) = (0.0, 0.0);
        match (&mut track.tape, lane.phase) {
            (Some(tape), Phase::Playing | Phase::Leaving) => {
                tape.read(input, paces, self.rate);
                if tape.ended() {
                    lane.phase = Phase::Leaving;
                }
            }
            _ => *input = [0.0; BLOCK],
        }
        if lane.phase == Phase::Playing {
            gain = before.gain + (cue.gain - before.gain) * self.pulls.gain;
            send = before.send + (cue.send - before.send) * self.pulls.gain;
        }
        lane.knobs = knobs(&self.ears, lane.way, gain, send);
        let notch = Shape::of(lane.way).notch;
        bank.tune(index % LANES, lane.octave.exp2(), notch, self.rate);
        [before, lane.knobs]
    }

    fn settle(&mut self) {
        let seconds = BLOCK as f32 / self.rate;
        for track in self.tracks.iter_mut().filter(|track| !track.done) {
            let Some(tape) = &mut track.tape else {
                continue;
            };
            if track.wait > 0.0 {
                track.wait -= seconds;
                self.changed |= track.wait <= 0.0;
                continue;
            }
            let flushing = track
                .lane
                .is_some_and(|lane| self.lanes[lane].phase == Phase::Flushing);
            let unheard = track.lane.is_none() && !(track.chosen && tape.fresh());
            if unheard || flushing {
                tape.skip(track.cue.pace * bent(track.cue.speed), self.rate);
            }
            if tape.ended() && track.lane.is_none() {
                track.done = true;
            }
        }
        for lane in &mut self.lanes {
            match lane.phase {
                Phase::Leaving => lane.phase = Phase::Flushing,
                Phase::Flushing => {
                    let track = &mut self.tracks[lane.track];
                    let ended = track.tape.as_ref().is_some_and(Tape::ended);
                    track.lane = None;
                    track.done = track.cue.stop || ended;
                    lane.phase = Phase::Idle;
                    lane.knobs = Knobs::default();
                    self.changed = true;
                }
                _ => {}
            }
        }
    }

    fn render(&mut self) {
        self.receive();
        if self.changed {
            self.choose();
        }
        let mut out = [[0.0; BLOCK]; 2];
        let mut sent = [Vec4::ZERO; BLOCK];
        for bank in 0..self.banks.len() {
            let first = bank * LANES;
            let lanes = &self.lanes[first..first + LANES];
            if lanes.iter().all(|lane| lane.phase == Phase::Idle) {
                continue;
            }
            let knobs = std::array::from_fn(|lane| self.advance(first + lane));
            self.banks[bank].play(&knobs, self.rate, &mut out, &mut sent);
        }
        self.settle();
        self.surround(&sent.map(Vec4::element_sum), &mut out);
        self.block = [[0.0; 2]; BLOCK];
        if let Some(source) = &mut self.under {
            source.fill(&mut self.block, self.rate);
        }
        let [old, wanted] = self.volume;
        let volume = old + (wanted - old) * self.pulls.gain;
        let step = (volume - old) / BLOCK as f32;
        for (time, frame) in self.block.iter_mut().enumerate() {
            let level = old + step * (time + 1) as f32;
            for (side, sample) in frame.iter_mut().enumerate() {
                *sample = soft((*sample + out[side][time]) * level);
            }
        }
        self.volume[0] = volume;
    }

    fn surround(&mut self, sent: &[f32; BLOCK], out: &mut Sides) {
        let pull = self.pulls.room;
        let glide = |value: &mut f32, goal: f32| *value += (goal - *value) * pull;
        glide(&mut self.room.decay[0], self.wanted.decay[0]);
        glide(&mut self.room.decay[1], self.wanted.decay[1]);
        glide(&mut self.room.wet, self.wanted.wet);
        for (bounce, aim) in self.bounces.iter_mut().zip(&self.aims) {
            bounce.way += (aim.way - bounce.way) * self.pulls.way;
            bounce.distance = aim.distance;
            bounce.level = aim.level;
        }
        self.taps.play(sent, &self.bounces, &self.ears, self.rate, out);
        self.tank.play(sent, &self.room, self.rate, out);
    }
}

impl Source for Mixer {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        if rate != self.rate {
            self.tune(rate);
        }
        let mut done = 0;
        while done < frames.len() {
            if self.used == BLOCK {
                self.render();
                self.used = 0;
            }
            let count = (BLOCK - self.used).min(frames.len() - done);
            frames[done..done + count].copy_from_slice(&self.block[self.used..self.used + count]);
            self.used += count;
            done += count;
        }
    }
}

fn bent(speed: f32) -> f32 {
    (1.0 - speed / SOUND_SPEED).max(0.1)
}

fn knobs(ears: &Ears, way: Vec3, gain: f32, send: f32) -> Knobs {
    let shape = Shape::of(way);
    Knobs {
        gain,
        send,
        rear: shape.rear,
        depth: shape.depth,
        ears: ears.pair(way),
        live: true,
    }
}

fn soft(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= KNEE {
        return sample;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * ((size - KNEE) / room).tanh()).copysign(sample)
}
