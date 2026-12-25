use super::{BLOCK, Stream};
use crate::Clip;
use std::sync::{Arc, Mutex, PoisonError};

const TAPS: usize = 4;
const FASTEST: f32 = 8.0;
const RAW: usize = BLOCK * FASTEST as usize + TAPS + 2;

pub(super) enum Feed {
    Clip(Arc<Clip>),
    Stream(Mutex<Box<dyn Stream>>),
}

pub(super) struct Tape {
    pub feed: Feed,
    looped: bool,
    cursor: usize,
    share: f32,
    tail: [f32; TAPS],
    ended: bool,
    begun: bool,
}

impl Tape {
    pub fn new(feed: Feed, looped: bool) -> Self {
        Self {
            feed,
            looped,
            cursor: 0,
            share: 0.0,
            tail: [0.0; TAPS],
            ended: false,
            begun: false,
        }
    }

    pub fn at(mut self, seconds: f32) -> Self {
        if let Feed::Clip(clip) = &self.feed {
            let length = clip.samples.len();
            let place = (seconds.max(0.0) * clip.rate) as usize;
            self.cursor = if self.looped && length > 0 {
                place % length
            } else {
                place.min(length)
            };
        }
        self
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    pub fn fresh(&self) -> bool {
        !self.begun
    }

    fn steps(&self, pace: f32, rate: f32) -> f32 {
        let own = match &self.feed {
            Feed::Clip(clip) => clip.rate / rate,
            Feed::Stream(_) => 1.0,
        };
        (pace * own).clamp(0.0, FASTEST)
    }

    pub fn read(&mut self, out: &mut [f32; BLOCK], paces: [f32; 2], rate: f32) {
        self.begun = true;
        let [from, to] = paces.map(|pace| self.steps(pace, rate));
        let mut raw = [0.0; RAW];
        raw[..TAPS].copy_from_slice(&self.tail);
        let grow = (to - from) / BLOCK as f32;
        let mut place = self.share;
        let mut step = from + grow;
        let mut places = [0.0; BLOCK];
        for slot in &mut places {
            *slot = place;
            place += step;
            step += grow;
        }
        let whole = place as usize;
        self.pull(&mut raw[TAPS..TAPS + whole], rate);
        if self.share == 0.0 && from == 1.0 && to == 1.0 {
            out.copy_from_slice(&raw[1..=BLOCK]);
        } else {
            for (sample, place) in out.iter_mut().zip(places) {
                let base = place as usize;
                let taps: &[f32; TAPS] = raw[base..].first_chunk().unwrap_or(&[0.0; TAPS]);
                *sample = curve(taps, place - base as f32);
            }
        }
        self.tail.copy_from_slice(&raw[whole..whole + TAPS]);
        self.share = place - whole as f32;
    }

    pub fn skip(&mut self, pace: f32, rate: f32) {
        let Feed::Clip(clip) = &self.feed else {
            return;
        };
        self.begun = true;
        let length = clip.samples.len();
        let place = self.share + self.steps(pace, rate) * BLOCK as f32;
        self.share = place.fract();
        self.cursor += place as usize;
        if self.looped && length > 0 {
            self.cursor %= length;
        } else {
            self.ended |= self.cursor >= length + TAPS;
        }
        for (back, sample) in self.tail.iter_mut().rev().enumerate() {
            let index = match self.cursor.checked_sub(back + 1) {
                Some(index) => index,
                None if self.looped && length > 0 => (self.cursor + length * TAPS - back - 1) % length,
                None => usize::MAX,
            };
            *sample = clip.samples.get(index).copied().unwrap_or(0.0);
        }
    }

    fn pull(&mut self, raw: &mut [f32], rate: f32) {
        match &mut self.feed {
            Feed::Stream(_) if self.ended || raw.is_empty() => {}
            Feed::Stream(stream) => {
                let stream = stream.get_mut().unwrap_or_else(PoisonError::into_inner);
                self.ended = !stream.fill(raw, rate);
            }
            Feed::Clip(clip) => {
                let samples = &clip.samples;
                let mut done = 0;
                while done < raw.len() {
                    if self.looped && self.cursor >= samples.len() {
                        self.cursor = 0;
                    }
                    let left = samples.get(self.cursor..).unwrap_or(&[]);
                    let count = left.len().min(raw.len() - done);
                    if count == 0 {
                        break;
                    }
                    raw[done..done + count].copy_from_slice(&left[..count]);
                    self.cursor += count;
                    done += count;
                }
                self.cursor += raw.len() - done;
                self.ended |= self.cursor >= samples.len() + TAPS || samples.is_empty();
            }
        }
    }
}

pub(crate) fn curve([a, b, c, d]: &[f32; TAPS], share: f32) -> f32 {
    let slope = (c - a) * 0.5;
    let bend = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let twist = 0.5 * (d - a) + 1.5 * (b - c);
    ((twist * share + bend) * share + slope) * share + b
}

pub(super) fn weights(share: f32) -> [f32; TAPS] {
    let (square, cube) = (share * share, share * share * share);
    [
        -0.5 * share + square - 0.5 * cube,
        1.0 - 2.5 * square + 1.5 * cube,
        0.5 * share + 2.0 * square - 1.5 * cube,
        0.5 * (cube - square),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_starts_in_its_middle() {
        let samples: Vec<f32> = (0..4800).map(|index| index as f32 / 4800.0).collect();
        let clip = Arc::new(Clip {
            samples,
            rate: 48000.0,
        });
        let heard = |seconds: f32, looped: bool| {
            let mut out = [0.0; BLOCK];
            let mut tape = Tape::new(Feed::Clip(clip.clone()), looped).at(seconds);
            tape.read(&mut out, [1.0; 2], 48000.0);
            out[BLOCK - 1]
        };
        let ahead = heard(0.05, false) - heard(0.0, false);
        assert!((ahead - 0.5).abs() < 1e-3, "{ahead}");
        assert!((heard(0.15, true) - heard(0.05, true)).abs() < 1e-3);
        assert_eq!(heard(0.2, false), 0.0);
    }
}
