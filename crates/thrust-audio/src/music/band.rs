use super::reel::{PART, PARTS, Part};
use super::{Change, DeckDials, Dials, MOST_LAYERS, Song};
use crate::{Frame, Source};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError};

const DECKS: usize = 4;
const SHORTEST: f32 = 0.005;
const DUCK_DOWN: f32 = 0.08;
const DUCK_UP: f32 = 0.4;

pub(crate) struct Order {
    pub deck: Option<Deck>,
    pub change: Change,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Playing,
    Hungry,
    Ended,
}

pub(crate) struct Deck {
    dials: Arc<DeckDials>,
    ready: Receiver<Part>,
    used: SyncSender<Part>,
    part: Option<Part>,
    done: Vec<Part>,
    at: usize,
    state: State,
    rate: f32,
    bar: f32,
    volume: f32,
    layers: usize,
    levels: [f32; MOST_LAYERS],
    near: [Frame; 4],
    between: f32,
    primed: bool,
    played: u64,
    fade: f32,
    speed: f32,
}

pub struct Band {
    dials: Arc<Dials>,
    orders: Receiver<Order>,
    retired: SyncSender<Deck>,
    decks: [Option<Deck>; DECKS],
    now: Option<usize>,
    waiting: Option<(Deck, Change, Option<f64>)>,
    waste: Option<Deck>,
    volume: f32,
    duck: f32,
    open: f32,
}

fn curve([a, b, c, d]: [f32; 4], at: f32) -> f32 {
    let slope = [(c - a) * 0.5, (d - b) * 0.5];
    let (square, cube) = (at * at, at * at * at);
    b * (2.0 * cube - 3.0 * square + 1.0)
        + slope[0] * (cube - 2.0 * square + at)
        + c * (3.0 * square - 2.0 * cube)
        + slope[1] * (cube - square)
}

fn pull(seconds: f32, rate: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(SHORTEST) * rate)).exp()
}

impl Deck {
    pub fn new(song: &Song, dials: Arc<DeckDials>, ready: Receiver<Part>, used: SyncSender<Part>) -> Self {
        let rate = song.layers.first().map_or(48_000, crate::Track::rate) as f32;
        Self {
            dials,
            ready,
            used,
            part: None,
            done: Vec::with_capacity(PARTS),
            at: 0,
            state: State::Hungry,
            rate,
            bar: song.bar * rate,
            volume: song.volume,
            layers: song.layers.len(),
            levels: [-1.0; MOST_LAYERS],
            near: [[0.0; 2]; 4],
            between: 0.0,
            primed: false,
            played: 0,
            fade: 1.0,
            speed: 0.0,
        }
    }

    fn feed(&mut self) -> bool {
        let done = self.part.as_ref().is_none_or(|part| self.at >= part.count);
        if !done {
            return true;
        }
        if let Some(part) = self.part.take() {
            let last = part.last;
            if let Err(TrySendError::Full(part) | TrySendError::Disconnected(part)) = self.used.try_send(part)
            {
                self.done.push(part);
            }
            if last {
                self.state = State::Ended;
                return false;
            }
        }
        self.at = 0;
        match self.ready.try_recv() {
            Ok(part) => {
                self.state = State::Playing;
                self.part = Some(part);
                self.feed()
            }
            Err(TryRecvError::Empty) => {
                self.state = State::Hungry;
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.state = State::Ended;
                false
            }
        }
    }

    fn step(&mut self, glide: f32) -> Option<Frame> {
        if !self.feed() {
            return None;
        }
        let part = self.part.as_ref()?;
        let mut mixed = [0.0; 2];
        let levels = self.levels.iter_mut().zip(&self.dials.layers);
        for (layer, (level, dial)) in levels.take(self.layers).enumerate() {
            let wanted = dial.get();
            *level = if *level < 0.0 {
                wanted
            } else {
                *level + (wanted - *level) * glide
            };
            let frame = part.frames[layer * PART + self.at];
            mixed[0] += frame[0] * *level;
            mixed[1] += frame[1] * *level;
        }
        self.at += 1;
        self.played += 1;
        Some(mixed)
    }

    fn next(&mut self, step: f32, glide: f32) -> Option<Frame> {
        if !self.primed {
            for place in 1..4 {
                let Some(frame) = self.step(glide) else {
                    self.between = 1.0;
                    return None;
                };
                self.near[place] = frame;
            }
            self.near[0] = self.near[1];
            self.between = 0.0;
            self.primed = true;
        }
        while self.between >= 1.0 {
            let frame = match self.step(glide) {
                Some(frame) => frame,
                None if self.state == State::Ended => [0.0; 2],
                None => return None,
            };
            self.near.rotate_left(1);
            self.near[3] = frame;
            self.between -= 1.0;
        }
        let side = |side: usize| curve(self.near.map(|frame| frame[side]), self.between);
        let gain = self.volume * (self.fade * FRAC_PI_2).sin();
        let out = [side(0) * gain, side(1) * gain];
        self.between += step;
        Some(out)
    }

    fn leave(&mut self, seconds: f32) {
        self.speed = -1.0 / seconds.max(SHORTEST);
    }

    fn until_bar(&self, rate: f32) -> f64 {
        if self.bar < 1.0 {
            return 0.0;
        }
        let bar = f64::from(self.bar);
        let at = (self.played.saturating_sub(3)) as f64 + f64::from(self.between);
        (bar - at % bar) * f64::from(rate / self.rate)
    }
}

impl Band {
    pub(crate) fn new(dials: Arc<Dials>, orders: Receiver<Order>, retired: SyncSender<Deck>) -> Self {
        Self {
            dials,
            orders,
            retired,
            decks: [const { None }; DECKS],
            now: None,
            waiting: None,
            waste: None,
            volume: 1.0,
            duck: 1.0,
            open: 1.0,
        }
    }

    fn retire(&mut self, deck: Deck) {
        deck.dials.ended.set(1.0);
        if let Err(TrySendError::Full(deck)) = self.retired.try_send(deck) {
            self.waste = Some(deck);
        }
    }

    fn listen(&mut self, rate: f32) {
        while self.waste.is_none()
            && let Ok(order) = self.orders.try_recv()
        {
            if let Some((deck, ..)) = self.waiting.take() {
                self.retire(deck);
            }
            match order.deck {
                Some(deck) => self.waiting = Some((deck, order.change, None)),
                None => self.clear(order.change.fade),
            }
        }
        if self.waste.is_none() {
            let gone = |deck: &Deck| deck.state == State::Ended && deck.between >= 1.0 || deck.fade <= 0.0;
            for place in 0..DECKS {
                if self.waste.is_none()
                    && let Some(deck) = self.decks[place].take_if(|deck| gone(deck))
                {
                    self.now = self.now.filter(|now| *now != place);
                    self.retire(deck);
                }
            }
        } else if let Some(deck) = self.waste.take() {
            self.retire(deck);
        }
        let now = self.now.and_then(|now| self.decks[now].as_ref());
        if let Some((deck, change, start)) = &mut self.waiting
            && start.is_none()
            && (deck.feed() || deck.state == State::Ended)
        {
            let bar = now.filter(|_| change.at_bar);
            *start = Some(bar.map_or(0.0, |now| now.until_bar(rate)));
        }
    }

    fn clear(&mut self, fade: f32) {
        self.now = None;
        for deck in self.decks.iter_mut().flatten() {
            if deck.speed >= 0.0 {
                deck.leave(fade);
            }
        }
    }

    fn enter(&mut self) {
        let Some(place) = self.decks.iter().position(Option::is_none) else {
            return;
        };
        if let Some((mut deck, change, _)) = self.waiting.take() {
            if self.now.is_some() && !change.at_bar {
                deck.fade = 0.0;
                deck.speed = 1.0 / change.fade.max(SHORTEST);
            }
            self.clear(change.fade);
            self.decks[place] = Some(deck);
            self.now = Some(place);
        }
    }
}

impl Source for Band {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        self.listen(rate);
        let [volume, duck] = [self.dials.volume.get(), self.dials.duck.get()];
        let open = 1.0 - self.dials.paused.get();
        let down = if duck < self.duck { DUCK_DOWN } else { DUCK_UP };
        let pulls = [pull(0.02, rate), pull(down, rate), pull(0.02, rate)];
        let mut glides = [0.0; DECKS];
        for (glide, deck) in glides.iter_mut().zip(&self.decks) {
            if let Some(deck) = deck {
                *glide = pull(deck.dials.glide.get() / 3.0, deck.rate);
            }
        }
        let mut hungry = false;
        for frame in frames {
            *frame = [0.0; 2];
            self.volume += (volume - self.volume) * pulls[0];
            self.duck += (duck - self.duck) * pulls[1];
            self.open += (open - self.open) * pulls[2];
            if open == 0.0 && self.open < 1e-3 {
                continue;
            }
            if let Some((_, _, Some(start))) = &mut self.waiting {
                *start -= 1.0;
                if *start < 0.0 {
                    self.enter();
                }
            }
            for (deck, glide) in self.decks.iter_mut().zip(glides) {
                let Some(deck) = deck.as_mut().filter(|deck| deck.fade > 0.0 || deck.speed > 0.0) else {
                    continue;
                };
                if deck.state == State::Ended && deck.between >= 1.0 && deck.part.is_none() {
                    continue;
                }
                if deck.speed != 0.0 {
                    deck.fade = (deck.fade + deck.speed / rate).clamp(0.0, 1.0);
                }
                if let Some([left, right]) = deck.next(deck.rate / rate, glide) {
                    frame[0] += left;
                    frame[1] += right;
                } else {
                    hungry |= deck.state == State::Hungry;
                }
            }
            let gain = self.volume * self.duck * self.open;
            frame[0] *= gain;
            frame[1] *= gain;
        }
        if hungry {
            self.dials.gaps.fetch_add(1, Ordering::Relaxed);
        }
        for deck in self.decks.iter().flatten() {
            deck.dials.played.store(deck.played, Ordering::Relaxed);
        }
    }
}
