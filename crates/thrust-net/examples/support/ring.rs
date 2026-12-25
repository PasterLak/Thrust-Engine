use thrust_core::{Fnv, Random};
use thrust_net::{Rewind, Turn};

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const PUNCH: u8 = 4;
const WIDE: f32 = 6.0;
const REACH: f32 = 0.9;
const TICK: f32 = 1.0 / 60.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Fighter {
    pub place: f32,
    pub speed: f32,
    pub health: i32,
    pub rest: u8,
}

pub struct Ring {
    pub fighters: Vec<Fighter>,
    pub history: Vec<u64>,
    pub heard: u32,
    pub spoil: Option<u32>,
    pub state_bytes: usize,
    random: Random,
    held: u8,
    left: u32,
}

impl Ring {
    pub fn new(seats: usize, seed: u64) -> Self {
        let fighter = |seat: usize| Fighter {
            place: seat as f32 * 2.0 - seats as f32 + 1.0,
            health: 1000,
            ..Fighter::default()
        };
        Self {
            fighters: (0..seats).map(fighter).collect(),
            history: Vec::with_capacity(1 << 16),
            heard: 0,
            spoil: None,
            state_bytes: 0,
            random: Random::new(seed),
            held: 0,
            left: 0,
        }
    }
}

impl Rewind for Ring {
    type State = Vec<u8>;

    fn command(&mut self, command: &mut Vec<u8>) {
        if self.left == 0 {
            self.left = 5 + self.random.index(25) as u32;
            self.held = self.random.index(8) as u8;
        }
        self.left -= 1;
        command.push(self.held);
    }

    fn save(&self, state: &mut Vec<u8>) {
        state.clear();
        for fighter in &self.fighters {
            state.extend(fighter.place.to_le_bytes());
            state.extend(fighter.speed.to_le_bytes());
            state.extend(fighter.health.to_le_bytes());
            state.push(fighter.rest);
        }
        state.resize(state.len().max(self.state_bytes), 0);
    }

    fn load(&mut self, state: &Vec<u8>) {
        for (fighter, bytes) in self.fighters.iter_mut().zip(state.as_chunks::<13>().0) {
            let word = |at: usize| [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
            *fighter = Fighter {
                place: f32::from_le_bytes(word(0)),
                speed: f32::from_le_bytes(word(4)),
                health: i32::from_le_bytes(word(8)),
                rest: bytes[12],
            };
        }
    }

    fn proof(state: &Vec<u8>) -> u64 {
        Fnv::default().write(state).finish()
    }

    fn step(&mut self, turn: &Turn<'_>) {
        for (fighter, command) in self.fighters.iter_mut().zip(turn.commands()) {
            let held = command.first().copied().unwrap_or(0);
            let way = f32::from(held & RIGHT != 0) - f32::from(held & LEFT != 0);
            fighter.speed += (way * 4.0 - fighter.speed) * 0.2;
            fighter.place = (fighter.place + fighter.speed * TICK).clamp(-WIDE, WIDE);
            fighter.rest = fighter.rest.saturating_sub(1);
            if held & PUNCH != 0 && fighter.rest == 0 {
                fighter.rest = 20;
                self.heard += u32::from(!turn.again);
            }
        }
        for seat in 0..self.fighters.len() {
            for other in 0..self.fighters.len() {
                let (puncher, fighter) = (self.fighters[other], &mut self.fighters[seat]);
                let gap = fighter.place - puncher.place;
                if other != seat && puncher.rest == 17 && gap.abs() < REACH {
                    fighter.health -= 7;
                    fighter.speed += gap.signum() * 5.0;
                }
            }
        }
        if self.spoil == Some(turn.tick) {
            self.fighters[0].place += 0.001;
        }
        let sum = |sum: Fnv, fighter: &Fighter| {
            let words = [
                fighter.place.to_bits(),
                fighter.speed.to_bits(),
                fighter.health as u32,
                u32::from(fighter.rest),
            ];
            words.iter().fold(sum, |sum, word| sum.write(&word.to_le_bytes()))
        };
        let place = turn.tick as usize;
        self.history.resize(self.history.len().max(place + 1), 0);
        self.history[place] = self.fighters.iter().fold(Fnv::default(), sum).finish();
    }
}
