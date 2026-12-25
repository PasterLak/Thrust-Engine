use crate::colors::paint;
use crate::decoder::Decoder;
use crate::reel::Reel;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use thrust_core::{Error, Result};

const BUFFERS: usize = 4;
const TRIES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieDesc {
    pub threads: usize,
    pub looped: bool,
}

struct Frame {
    number: i64,
    pixels: Vec<u32>,
}

struct State {
    ready: VecDeque<Frame>,
    spare: Vec<Vec<u32>>,
    next: i64,
    turn: u32,
    done: bool,
    closed: bool,
    failed: Option<Error>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct Movie {
    reel: Reel,
    looped: bool,
    shown: Option<Frame>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

struct Worker {
    reel: Reel,
    looped: bool,
    sent: i64,
    turn: u32,
}

impl Default for MovieDesc {
    fn default() -> Self {
        Self {
            threads: 2,
            looped: false,
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(state).unwrap_or_else(PoisonError::into_inner)
    }
}

fn beginning(reel: &Reel, frame: i64) -> i64 {
    let count = reel.frames() as i64;
    frame - frame % count + reel.begin((frame % count) as usize) as i64
}

impl Worker {
    fn send(&mut self, decoder: &mut Decoder) -> Result<bool> {
        let count = self.reel.frames() as i64;
        if !self.looped && self.sent >= count {
            return Ok(false);
        }
        let packet = self.reel.packet((self.sent % count) as usize);
        self.sent += i64::from(decoder.send(packet, self.sent)?);
        Ok(true)
    }

    fn decode(&mut self, decoder: &mut Decoder, wanted: i64, pixels: &mut [u32]) -> Result<()> {
        let size = self.reel.size().map(|side| side as usize);
        let mut idle = 0;
        while idle < TRIES {
            let sent = self.send(decoder)?;
            let number = decoder.receive(|planes| {
                if planes.size != size {
                    return Err(Error::new("video.decode", "the size of the picture changes"));
                }
                if planes.time == wanted {
                    paint(planes, pixels);
                }
                Ok(planes.time)
            })?;
            match number.transpose()? {
                Some(number) if number >= wanted => return Ok(()),
                Some(_) => idle = 0,
                None => idle += usize::from(!sent),
            }
        }
        Err(Error::new("video.decode", "a picture is missing"))
    }

    fn run(mut self, threads: usize, shared: &Shared) {
        let mut decoder = match Decoder::new(threads) {
            Ok(decoder) => decoder,
            Err(error) => {
                let mut state = shared.lock();
                (state.failed, state.done) = (Some(error), true);
                shared.changed.notify_all();
                return;
            }
        };
        let count = self.reel.frames() as i64;
        loop {
            let mut state = shared.lock();
            while !state.closed && (state.done || state.spare.is_empty()) {
                state = shared.wait(state);
            }
            if state.closed {
                return;
            }
            let (wanted, turn) = (state.next, state.turn);
            let Some(mut pixels) = state.spare.pop() else {
                continue;
            };
            drop(state);
            if turn != self.turn {
                decoder.flush();
                self.sent = beginning(&self.reel, wanted);
                self.turn = turn;
            }
            let decoded = self.decode(&mut decoder, wanted, &mut pixels);
            let mut state = shared.lock();
            if state.turn != turn {
                state.spare.push(pixels);
            } else if let Err(error) = decoded {
                state.spare.push(pixels);
                state.failed = Some(error);
                state.done = true;
            } else {
                state.ready.push_back(Frame {
                    number: wanted,
                    pixels,
                });
                state.next = wanted + 1;
                state.done = !self.looped && state.next >= count;
            }
            shared.changed.notify_all();
        }
    }
}

impl Movie {
    pub fn new(reel: Reel, desc: &MovieDesc) -> Result<Self> {
        let area = reel.size().iter().product::<u32>() as usize;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                ready: VecDeque::with_capacity(BUFFERS),
                spare: (0..BUFFERS).map(|_| vec![0; area]).collect(),
                next: 0,
                turn: 0,
                done: false,
                closed: false,
                failed: None,
            }),
            changed: Condvar::new(),
        });
        let worker = Worker {
            reel: reel.clone(),
            looped: desc.looped,
            sent: 0,
            turn: 0,
        };
        let own = shared.clone();
        let threads = desc.threads.max(1);
        let thread = std::thread::Builder::new().name("thrust-video".into());
        let worker = thread
            .spawn(move || worker.run(threads, &own))
            .map_err(Error::wrap("video.thread", "the decoder"))?;
        Ok(Self {
            reel,
            looped: desc.looped,
            shown: None,
            shared,
            worker: Some(worker),
        })
    }

    pub fn reel(&self) -> &Reel {
        &self.reel
    }

    pub fn pixels(&self) -> Option<&[u32]> {
        self.shown.as_ref().map(|frame| &frame.pixels[..])
    }

    pub fn frame(&self) -> Option<usize> {
        let count = self.reel.frames() as i64;
        self.shown.as_ref().map(|frame| (frame.number % count) as usize)
    }

    pub fn ended(&self, seconds: f64) -> bool {
        !self.looped && seconds >= self.reel.seconds()
    }

    pub fn show(&mut self, seconds: f64) -> Result<bool> {
        self.turn_to(seconds, false)
    }

    pub fn wait(&mut self, seconds: f64) -> Result<bool> {
        self.turn_to(seconds, true)
    }

    fn turn_to(&mut self, seconds: f64, waits: bool) -> Result<bool> {
        let last = if self.looped {
            i64::MAX
        } else {
            self.reel.frames() as i64 - 1
        };
        let wanted = ((seconds * self.reel.rate() + 1e-6).floor() as i64).clamp(0, last);
        let before = self.shown.as_ref().map(|frame| frame.number);
        if before == Some(wanted) {
            return Ok(false);
        }
        let mut state = self.shared.lock();
        let oldest = state.ready.front().map_or(state.next, |frame| frame.number);
        if wanted < oldest || beginning(&self.reel, wanted) > state.next {
            while let Some(frame) = state.ready.pop_front() {
                state.spare.push(frame.pixels);
            }
            state.next = wanted;
            state.turn = state.turn.wrapping_add(1);
            state.done = false;
            self.shared.changed.notify_all();
        }
        let mut turned = false;
        loop {
            while state.ready.front().is_some_and(|frame| frame.number <= wanted) {
                let old = std::mem::replace(&mut self.shown, state.ready.pop_front());
                state.spare.extend(old.map(|frame| frame.pixels));
                self.shared.changed.notify_all();
                turned = true;
            }
            if let Some(error) = state.failed.take() {
                return Err(error);
            }
            let there = self.shown.as_ref().is_some_and(|frame| frame.number == wanted);
            if !waits || there || state.done {
                return Ok(turned);
            }
            state = self.shared.wait(state);
        }
    }
}

impl Drop for Movie {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
        if let Some(worker) = self.worker.take() {
            drop(worker.join());
        }
    }
}
