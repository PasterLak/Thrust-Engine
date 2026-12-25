use super::pace::Pace;
use super::talker::failed;
use super::{FRAME, HEAD, RATE, VoicePacket, loudness};
use crate::Stream;
use opus_pure::OpusDecoder;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use thrust_core::Result;

const SLOTS: usize = 32;
const SHORTEST: usize = 2;
const LONGEST: usize = 10;
const GUESSES: usize = 5;
const CALM: usize = 500;
const QUIET: f32 = 0.01;

#[derive(Default)]
struct Shared {
    loud: AtomicU32,
    lost: AtomicU32,
    delay: AtomicU32,
}

pub struct Mouth {
    to: SyncSender<VoicePacket>,
    shared: Arc<Shared>,
}

pub struct Speech {
    from: Receiver<VoicePacket>,
    shared: Arc<Shared>,
    decoder: OpusDecoder,
    slots: [Option<VoicePacket>; SLOTS],
    next: Option<u16>,
    ended: Option<u16>,
    waited: usize,
    target: usize,
    guessed: usize,
    calm: usize,
    frame: [f32; FRAME],
    at: usize,
    pace: Pace,
}

pub fn speech() -> Result<(Mouth, Speech)> {
    let (to, from) = sync_channel(SLOTS);
    let shared = Arc::new(Shared::default());
    let mouth = Mouth {
        to,
        shared: shared.clone(),
    };
    let speech = Speech {
        from,
        shared,
        decoder: OpusDecoder::new(RATE as i32, 1).map_err(failed)?,
        slots: [None; SLOTS],
        next: None,
        ended: None,
        waited: 0,
        target: SHORTEST + 1,
        guessed: 0,
        calm: 0,
        frame: [0.0; FRAME],
        at: FRAME,
        pace: Pace::default(),
    };
    Ok((mouth, speech))
}

fn number(packet: &VoicePacket) -> u16 {
    u16::from_le_bytes([packet[0], packet[1]])
}

fn ahead(a: u16, b: u16) -> i16 {
    a.wrapping_sub(b) as i16
}

impl Mouth {
    pub fn accept(&self, bytes: &[u8]) -> bool {
        bytes.len() > HEAD && VoicePacket::new(bytes).is_some_and(|packet| self.to.try_send(packet).is_ok())
    }

    pub fn loudness(&self) -> f32 {
        f32::from_bits(self.shared.loud.load(Ordering::Relaxed))
    }

    pub fn lost(&self) -> u32 {
        self.shared.lost.load(Ordering::Relaxed)
    }

    pub fn delay(&self) -> f32 {
        self.shared.delay.load(Ordering::Relaxed) as f32 * FRAME as f32 / RATE
    }
}

impl Speech {
    fn receive(&mut self) {
        while let Ok(packet) = self.from.try_recv() {
            let own = number(&packet);
            if let Some(next) = self.next {
                let step = ahead(own, next);
                if step < 0 && step > -(SLOTS as i16) {
                    self.target = (self.target + 1).min(LONGEST);
                    self.calm = 0;
                    continue;
                }
                if !(0..SLOTS as i16).contains(&step) {
                    self.stop();
                    self.slots = [None; SLOTS];
                }
            } else if self
                .ended
                .is_some_and(|end| (-(SLOTS as i16)..=0).contains(&ahead(own, end)))
            {
                continue;
            }
            self.slots[usize::from(own) % SLOTS] = Some(packet);
        }
    }

    fn waiting(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    fn held(&self, wanted: u16) -> Option<VoicePacket> {
        self.slots[usize::from(wanted) % SLOTS].filter(|packet| number(packet) == wanted)
    }

    fn stop(&mut self) {
        self.ended = self.next.take().map(|next| next.wrapping_sub(1)).or(self.ended);
        (self.waited, self.guessed) = (0, 0);
    }

    fn first(&self) -> Option<u16> {
        let numbers = self.slots.iter().flatten().map(number);
        numbers.reduce(|a, b| if ahead(b, a) < 0 { b } else { a })
    }

    fn advance(&mut self) {
        self.receive();
        self.frame.fill(0.0);
        if self.next.is_none() {
            let Some(first) = self.first() else {
                return;
            };
            self.waited += 1;
            if self.waiting() < self.target && self.waited <= self.target {
                return;
            }
            let _ = self.decoder.reset_state();
            self.next = Some(first);
        }
        self.calm += 1;
        if self.calm == CALM {
            self.calm = 0;
            self.target = (self.target - 1).max(SHORTEST);
        }
        self.speak();
        if self.waiting() > self.target + 2 && loudness(&self.frame) < QUIET {
            self.speak();
        }
        while self.waiting() > self.target + LONGEST && self.next.is_some() {
            self.speak();
        }
    }

    fn tidy(&mut self, sound: bool) {
        for sample in &mut self.frame {
            *sample = if sound && sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
    }

    fn speak(&mut self) {
        let Some(next) = self.next else {
            return;
        };
        let after = next.wrapping_add(1);
        if let Some(packet) = self.held(next) {
            self.slots[usize::from(next) % SLOTS] = None;
            self.guessed = 0;
            let done = self.decoder.decode(&packet[HEAD..], FRAME, &mut self.frame);
            self.next = Some(after);
            self.tidy(done.is_ok());
            if packet[2] & 1 != 0 {
                self.stop();
            }
            return;
        }
        self.shared.lost.fetch_add(1, Ordering::Relaxed);
        self.guessed += 1;
        let done = match self.held(after) {
            Some(packet) => self.decoder.decode_fec(&packet[HEAD..], FRAME, &mut self.frame),
            None => self.decoder.decode(&[], FRAME, &mut self.frame),
        };
        self.tidy(done.is_ok());
        self.next = Some(after);
        if self.guessed >= GUESSES && self.held(after).is_none() {
            self.stop();
        }
    }
}

impl Stream for Speech {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        let step = RATE / rate.max(1_000.0);
        for sample in &mut *samples {
            while self.pace.hungry() {
                if self.at == FRAME {
                    self.at = 0;
                    self.advance();
                }
                self.pace.give(self.frame[self.at]);
                self.at += 1;
            }
            *sample = self.pace.take(step);
        }
        let shared = &self.shared;
        shared.loud.store(loudness(samples).to_bits(), Ordering::Relaxed);
        shared.delay.store(self.target as u32, Ordering::Relaxed);
        true
    }
}
