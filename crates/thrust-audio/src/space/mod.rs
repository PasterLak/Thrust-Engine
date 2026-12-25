mod bank;
mod ear;
mod link;
mod mixer;
mod paths;
mod room;
mod tank;
pub(crate) mod tape;
mod taps;
mod walls;

pub use mixer::Mixer;
pub use paths::{MOST_OPENINGS, Opening};
pub use room::Room;
pub use walls::{Boxes, Hit, Material, Walls};

use crate::Clip;
use ear::SOUND_SPEED;
use link::{Bounce, Cue, End, Packet, Start};
use paths::{Paths, clear};
use room::Survey;
use std::sync::{Arc, Mutex, PoisonError};
use tape::{Feed, Tape};
use thrust_core::math::{Quat, Vec3};
use thrust_core::world::Shift;

const BLOCK: usize = 128;
const TAPS: usize = 6;
const ROOM_RAYS: usize = 8;
pub const GROUPS: usize = 8;
const CLOSE: f32 = 0.2;
const FASTEST: f32 = 300.0;
const JUMP: f32 = 2.0;
const OPEN_CUTOFF: f32 = 20_000.0;
const DOOR_CUTOFF: f32 = 16_000.0;
const AIR_CUTOFF: f32 = 43_800.0;
const EDGES: [Vec3; 5] = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y];

pub trait Stream: Send + 'static {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool;
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub sounds: usize,
    pub voices: usize,
    pub rays: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Listener {
    pub position: Vec3,
    pub turn: Quat,
}

#[derive(Clone, Copy, Debug)]
pub struct Sound {
    pub position: Vec3,
    pub loudness: f32,
    pub near: f32,
    pub reach: f32,
    pub size: f32,
    pub pace: f32,
    pub looped: bool,
    pub travels: bool,
    pub doppler: bool,
    pub group: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundId {
    slot: usize,
    generation: u32,
}

struct Slot {
    sound: Sound,
    generation: u32,
    used: bool,
    stopped: bool,
    pending: Option<Tape>,
    visible: f32,
    pass: f32,
    octave: f32,
    openings: u32,
    turn: usize,
    distance: Option<f32>,
    lean: Vec3,
}

pub struct Space {
    pub listener: Listener,
    pub volume: f32,
    pub groups: [f32; GROUPS],
    loudest: [f32; GROUPS],
    slots: Vec<Slot>,
    link: Mutex<(End, Box<Packet>)>,
    paths: Paths,
    survey: Survey,
    room: Option<Room>,
    ear: Option<Vec3>,
    rays: usize,
    next: usize,
    heard: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            sounds: 256,
            voices: 48,
            rays: 48,
        }
    }
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            loudness: 1.0,
            near: 1.0,
            reach: 100.0,
            size: 0.2,
            pace: 1.0,
            looped: false,
            travels: false,
            doppler: true,
            group: 0,
        }
    }
}

impl Slot {
    fn empty() -> Self {
        Self {
            sound: Sound::default(),
            generation: 0,
            used: false,
            stopped: false,
            pending: None,
            visible: 1.0,
            pass: 1.0,
            octave: OPEN_CUTOFF.log2(),
            openings: 0,
            turn: 0,
            distance: None,
            lean: Vec3::ZERO,
        }
    }

    fn look(&mut self, walls: &impl Walls, ear: Vec3, openings: &[Opening], first: bool) -> usize {
        let share = if first { 1.0 } else { 0.35 };
        let edge = if first {
            Vec3::ZERO
        } else {
            EDGES[self.turn % EDGES.len()]
        };
        let target = self.sound.position + edge * self.sound.size;
        let way = target - ear;
        let length = way.length();
        let limit = length - self.sound.size.max(0.05);
        self.turn = self.turn.wrapping_add(1);
        let mut rays = 1;
        let hit = (limit > 0.0)
            .then(|| walls.ray(ear, way / length, limit))
            .flatten();
        self.visible += (f32::from(hit.is_none()) - self.visible) * share;
        if let Some(near) = hit {
            rays += 1;
            let from = target - way / length * self.sound.size.max(0.05);
            let far = walls.ray(from, -way / length, limit);
            let mut material = near.material;
            if let Some(far) = far.filter(|far| near.distance + far.distance < limit - 0.5) {
                material.pass *= far.material.pass;
                material.cutoff = both(material.cutoff, far.material.cutoff);
            }
            self.pass += (material.pass - self.pass) * share;
            self.octave += (material.cutoff.max(20.0).log2() - self.octave) * share;
        }
        let test = |index: usize| {
            let opening = openings[index];
            opening.open > 0.0 && clear(walls, self.sound.position, opening.position, self.sound.size)
        };
        if first {
            self.openings = 0;
            for index in 0..openings.len() {
                self.openings |= u32::from(test(index)) << index;
            }
            rays += openings.len();
        } else if !openings.is_empty() {
            let index = self.turn % openings.len();
            self.openings = self.openings & !(1 << index) | u32::from(test(index)) << index;
            rays += 1;
        }
        rays
    }

    fn cue(&mut self, paths: &Paths, listener: &Listener, room: f32, seconds: f32) -> Cue {
        let sound = self.sound;
        let way = sound.position - listener.position;
        let distance = way.length();
        let straight = way / distance.max(1e-6);
        let hidden = 1.0 - self.visible;
        let through = self.visible + hidden * self.pass;
        let direct = sound.fall(distance) * through;
        let open = OPEN_CUTOFF.log2();
        let mut octave = self.octave + (open - self.octave) * self.visible;
        let mut path = distance;
        let (mut around, mut goal) = (0.0, Vec3::ZERO);
        let mut spread = through * (room / distance.max(1e-3)).min(1.0);
        if hidden > 0.01
            && let Some(door) = paths.best(sound.position, self.openings)
        {
            around = sound.fall(door.length) * door.level * hidden;
            let share = around * around / (around * around + direct * direct).max(1e-12);
            goal = ((door.aim - listener.position).normalize_or_zero() - straight) * share;
            octave += ((DOOR_CUTOFF / (1.0 + 4.0 * door.bend)).log2() - octave) * share;
            path += (door.length - distance) * share;
            spread = spread.hypot(door.level * hidden * (room / door.length).min(1.0));
        }
        let glide = if self.distance.is_some() {
            1.0 - (-seconds / 0.1).exp()
        } else {
            1.0
        };
        self.lean += (goal - self.lean) * glide;
        let speed = self
            .distance
            .map_or(0.0, |old| (distance - old) / seconds.max(1e-4));
        self.distance = Some(distance);
        let near = (distance / CLOSE).min(1.0);
        Cue {
            way: listener.turn.inverse() * (straight + self.lean) * near,
            gain: sound.loudness * direct.hypot(around),
            send: sound.loudness * sound.near.min(1.0) * spread * sound.window(path),
            octave: both(octave.exp2(), AIR_CUTOFF / path.max(1.0).sqrt()).log2(),
            speed: if sound.doppler && speed.abs() < FASTEST {
                speed
            } else {
                0.0
            },
            pace: sound.pace,
            stop: self.stopped,
        }
    }
}

impl Sound {
    fn window(&self, distance: f32) -> f32 {
        (1.0 - (distance / self.reach).powi(4)).max(0.0).powi(2)
    }

    fn fall(&self, distance: f32) -> f32 {
        self.near / distance.max(self.near) * self.window(distance)
    }
}

fn both(a: f32, b: f32) -> f32 {
    (1.0 / (1.0 / (a * a) + 1.0 / (b * b))).sqrt()
}

impl Space {
    pub fn new(limits: Limits) -> (Self, Mixer) {
        let limits = Limits {
            sounds: limits.sounds.max(1),
            voices: limits.voices.clamp(1, limits.sounds.max(1)),
            rays: limits.rays.max(8),
        };
        let (space, mixer, draft) = link::link(limits);
        let space = Self {
            listener: Listener::default(),
            volume: 1.0,
            groups: [1.0; GROUPS],
            loudest: [0.0; GROUPS],
            slots: std::iter::repeat_with(Slot::empty).take(limits.sounds).collect(),
            link: Mutex::new((space, draft)),
            paths: Paths::new(),
            survey: Survey::new(),
            room: None,
            ear: None,
            rays: limits.rays,
            next: 0,
            heard: 0,
        };
        (space, Mixer::new(mixer, limits))
    }

    pub fn bytes(limits: Limits) -> usize {
        size_of::<Self>() + limits.sounds * size_of::<Slot>() + Packet::bytes(limits)
    }

    pub fn play(&mut self, clip: &Arc<Clip>, sound: Sound) -> Option<SoundId> {
        self.play_from(clip, sound, 0.0)
    }

    pub fn play_from(&mut self, clip: &Arc<Clip>, sound: Sound, seconds: f32) -> Option<SoundId> {
        self.start(sound, || {
            Tape::new(Feed::Clip(clip.clone()), sound.looped).at(seconds)
        })
    }

    pub fn stream(&mut self, stream: Box<dyn Stream>, sound: Sound) -> Option<SoundId> {
        self.start(sound, || Tape::new(Feed::Stream(Mutex::new(stream)), false))
    }

    fn start(&mut self, sound: Sound, tape: impl FnOnce() -> Tape) -> Option<SoundId> {
        let slot = self.slots.iter().position(|slot| !slot.used)?;
        let generation = self.slots[slot].generation;
        self.slots[slot] = Slot {
            sound,
            generation,
            used: true,
            pending: Some(tape()),
            ..Slot::empty()
        };
        Some(SoundId { slot, generation })
    }

    pub fn sound_mut(&mut self, id: SoundId) -> Option<&mut Sound> {
        let slot = self.slots.get_mut(id.slot)?;
        (slot.used && slot.generation == id.generation && !slot.stopped).then_some(&mut slot.sound)
    }

    pub fn playing(&self, id: SoundId) -> bool {
        self.slots
            .get(id.slot)
            .is_some_and(|slot| slot.used && slot.generation == id.generation && !slot.stopped)
    }

    pub fn stop(&mut self, id: SoundId) {
        if self.playing(id) {
            let slot = &mut self.slots[id.slot];
            slot.stopped = true;
            if slot.pending.take().is_some() {
                slot.free();
            }
        }
    }

    pub fn heard(&self) -> usize {
        self.heard
    }

    pub fn loudest(&self, group: u8) -> f32 {
        self.loudest.get(usize::from(group)).copied().unwrap_or(0.0)
    }

    pub fn set_openings(&mut self, openings: &[Opening]) {
        self.paths.set(openings);
    }

    pub fn set_room(&mut self, room: Option<Room>) {
        self.room = room;
    }

    pub fn room(&self) -> Room {
        self.room.unwrap_or_else(|| self.survey.result().0)
    }

    pub fn shift(&mut self, shift: Shift) {
        let by = shift.meters();
        self.listener.position -= by;
        self.ear = self.ear.map(|ear| ear - by);
        self.paths.shift(by);
        for slot in &mut self.slots {
            slot.sound.position -= by;
        }
    }

    pub fn update(&mut self, seconds: f32, walls: &impl Walls) {
        let ear = self.listener.position;
        let jumped = self.ear.is_none_or(|old| old.distance(ear) > JUMP);
        self.ear = Some(ear);
        if jumped {
            self.survey.restart();
        }
        let mut rays = self.survey.look(walls, ear, ROOM_RAYS);
        rays += self.paths.look(walls, ear, jumped);
        self.paths.solve(ear);
        let (rays_room, mut bounces) = self.survey.result();
        let room = self.room.unwrap_or(rays_room);
        let back = self.listener.turn.inverse();
        for bounce in &mut bounces {
            bounce.way = back * bounce.way;
        }
        let limit = rays + self.rays;
        self.look(walls, ear, jumped, limit, rays);

        let (link, draft) = self.link.get_mut().unwrap_or_else(PoisonError::into_inner);
        self.loudest = [0.0; GROUPS];
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if !slot.used || slot.pending.as_ref().is_some_and(|_| slot.turn == 0) {
                continue;
            }
            let mut cue = slot.cue(&self.paths, &self.listener, room.size, seconds);
            let group = usize::from(slot.sound.group).min(GROUPS - 1);
            if !cue.stop {
                self.loudest[group] = self.loudest[group].max(cue.gain);
            }
            cue.gain *= self.groups[group];
            cue.send *= self.groups[group];
            draft.cues[index] = cue;
            if let Some(tape) = slot.pending.take() {
                let away = slot.distance.unwrap_or(0.0);
                let wait = if slot.sound.travels {
                    away / SOUND_SPEED
                } else {
                    0.0
                };
                draft.starts.push(Start {
                    slot: index,
                    tape,
                    wait,
                });
            }
        }
        draft.room = room;
        draft.bounces = bounces;
        draft.volume = self.volume;
        if let Ok(spare) = link.from.try_recv() {
            let full = std::mem::replace(draft, spare);
            let _ = link.to.try_send(full);
            self.heard = draft.heard;
            for (index, _) in draft.spent.drain(..) {
                self.slots[index].free();
            }
            draft.starts.clear();
        }
    }

    fn look(&mut self, walls: &impl Walls, ear: Vec3, all: bool, limit: usize, mut rays: usize) {
        let openings = &self.paths.openings;
        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.used && (all || slot.turn == 0))
        {
            if rays >= limit && !all {
                return;
            }
            rays += slot.look(walls, ear, openings, true);
        }
        for _ in 0..self.slots.len() {
            if rays >= limit {
                return;
            }
            self.next = (self.next + 1) % self.slots.len();
            let slot = &mut self.slots[self.next];
            if slot.used {
                rays += slot.look(walls, ear, openings, false);
            }
        }
    }
}

impl Slot {
    fn free(&mut self) {
        self.used = false;
        self.generation = self.generation.wrapping_add(1);
        self.pending = None;
    }
}
