use std::collections::HashMap;
use thrust_core::Random;
use thrust_core::math::{Vec2, vec2};
use thrust_net::{Authority, Forecast, Quantum, Reader, Shot, put_signed};

const DELTA: f32 = 1.0 / 60.0;
const HALF: f32 = 20.0;
const PLACE: Quantum = Quantum(1.0 / 512.0);
const PLAYER: u8 = 1;
const WALKER: u8 = 2;
const FIRST_WALKER: u32 = 1000;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Body {
    pub place: Vec2,
    pub speed: Vec2,
}

impl Body {
    fn advance(&mut self, push: Vec2) {
        self.speed = (self.speed + push * (40.0 * DELTA)) * 0.92;
        self.place += self.speed * DELTA;
        for axis in 0..2 {
            if self.place[axis].abs() > HALF {
                self.place[axis] = self.place[axis].clamp(-HALF, HALF);
                self.speed[axis] *= -0.5;
            }
        }
        let pillar = vec2(5.0, 3.0);
        let away = self.place - pillar;
        if away.length() < 2.0 {
            self.place = pillar + away.normalize_or(Vec2::X) * 2.0;
        }
        *self = self.kept();
    }

    fn codes(&self) -> [i32; 4] {
        [self.place.x, self.place.y, self.speed.x, self.speed.y].map(|value| PLACE.code(value))
    }

    fn kept(&self) -> Self {
        Self::from_codes(self.codes())
    }

    fn from_codes(codes: [i32; 4]) -> Self {
        let [x, y, u, v] = codes.map(|code| PLACE.value(code));
        Self {
            place: vec2(x, y),
            speed: vec2(u, v),
        }
    }

    fn show(&self, id: u32, kind: u8, shot: &mut Shot) {
        let mut bytes = [0; 16];
        for (part, code) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(self.codes()) {
            *part = code.to_le_bytes();
        }
        shot.put(id, kind, &bytes);
    }

    pub fn read(shot: &Shot, id: u32) -> Option<Self> {
        let record = shot.find(id)?;
        let (parts, _) = record.bytes.as_chunks::<4>();
        let codes: [i32; 4] =
            std::array::from_fn(|slot| parts.get(slot).map_or(0, |part| i32::from_le_bytes(*part)));
        Some(Self::from_codes(codes))
    }
}

fn push_of(command: &[u8]) -> Vec2 {
    let mut reader = Reader::new(command);
    let mut side = || reader.signed().unwrap_or(0).clamp(-100, 100) as f32 / 100.0;
    let push = vec2(side(), side());
    push.clamp_length_max(1.0)
}

#[derive(Default)]
pub struct Arena {
    pub bodies: Vec<Option<Body>>,
    pub walkers: Vec<Body>,
    pushes: Vec<Vec2>,
    pub letters: Vec<(u8, Vec<u8>)>,
    pub murmurs: Vec<(u8, Vec<u8>)>,
    pub joined: u32,
    pub left: u32,
}

impl Arena {
    pub fn new(walkers: usize) -> Self {
        let mut random = Random::new(5);
        let mut side = || random.range(-HALF, HALF);
        Self {
            bodies: vec![None; 256],
            pushes: vec![Vec2::ZERO; 256],
            walkers: (0..walkers)
                .map(|_| Body {
                    place: vec2(side(), side()),
                    speed: Vec2::ZERO,
                })
                .collect(),
            ..Self::default()
        }
    }
}

impl Authority for Arena {
    fn join(&mut self, player: u8) {
        self.bodies[usize::from(player)] = Some(Body::default());
        self.joined += 1;
    }

    fn leave(&mut self, player: u8) {
        self.bodies[usize::from(player)] = None;
        self.left += 1;
    }

    fn command(&mut self, player: u8, command: &[u8]) {
        self.pushes[usize::from(player)] = push_of(command);
    }

    fn step(&mut self, tick: u32) {
        for (body, push) in self.bodies.iter_mut().zip(&mut self.pushes) {
            if let Some(body) = body {
                body.advance(std::mem::take(push));
            }
        }
        for (index, walker) in self.walkers.iter_mut().enumerate() {
            let turn = tick as f32 * 0.01 + index as f32;
            if index % 4 != 0 {
                walker.advance(Vec2::from_angle(turn) * 0.4);
            }
        }
    }

    fn show(&mut self, _player: u8, shot: &mut Shot) {
        for (body, id) in self.bodies.iter().zip(0..) {
            if let Some(body) = body {
                body.show(id, PLAYER, shot);
            }
        }
        for (walker, id) in self.walkers.iter().zip(FIRST_WALKER..) {
            walker.show(id, WALKER, shot);
        }
    }

    fn letter(&mut self, player: u8, bytes: &[u8]) {
        self.letters.push((player, bytes.to_vec()));
    }

    fn murmur(&mut self, player: u8, bytes: &[u8]) {
        self.murmurs.push((player, bytes.to_vec()));
    }
}

pub struct Pilot {
    random: Random,
    push: Vec2,
    pub body: Body,
    foreseen: HashMap<u32, Body>,
    pub compared: u32,
    pub wrong: u32,
    pub worst: f32,
    pub letters: Vec<Vec<u8>>,
    pub murmurs: Vec<Vec<u8>>,
    pub quiet: bool,
}

impl Pilot {
    pub fn new(seed: u64) -> Self {
        Self {
            random: Random::new(seed),
            push: Vec2::ZERO,
            body: Body::default(),
            foreseen: HashMap::with_capacity(1024),
            compared: 0,
            wrong: 0,
            worst: 0.0,
            letters: Vec::new(),
            murmurs: Vec::new(),
            quiet: true,
        }
    }
}

impl Forecast for Pilot {
    fn command(&mut self, tick: u32, command: &mut Vec<u8>) {
        if tick.is_multiple_of(17) {
            self.push = vec2(self.random.range(-1.0, 1.0), self.random.range(-1.0, 1.0));
        }
        put_signed(command, (self.push.x * 100.0) as i32);
        put_signed(command, (self.push.y * 100.0) as i32);
    }

    fn restore(&mut self, player: u8, shot: &Shot) {
        let Some(body) = Body::read(shot, u32::from(player)) else {
            return;
        };
        if let Some(foreseen) = self.foreseen.get(&shot.tick)
            && !self.quiet
        {
            let away = foreseen.place.distance(body.place);
            self.compared += 1;
            self.wrong += u32::from(away > 0.0);
            self.worst = self.worst.max(away);
        }
        self.foreseen.retain(|tick, _| *tick > shot.tick);
        self.body = body;
    }

    fn step(&mut self, tick: u32, command: &[u8]) {
        self.body.advance(push_of(command));
        self.foreseen.insert(tick, self.body);
    }

    fn letter(&mut self, bytes: &[u8]) {
        self.letters.push(bytes.to_vec());
    }

    fn murmur(&mut self, bytes: &[u8]) {
        self.murmurs.push(bytes.to_vec());
    }
}
