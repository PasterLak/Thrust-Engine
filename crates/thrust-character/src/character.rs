use crate::gaits::{Body, RUN, WALK};
use crate::mannequin::Mannequin;
use crate::{LEFT_STEP, RIGHT_STEP};
use thrust_animation::{Cue, Gaze, Goal, Ground, Motion, Player, Pose, Stance, State};
use thrust_asset::{Clip, Skeleton};
use thrust_core::math::{Affine3A, Quat, Vec2, Vec3, vec2, vec3};
use thrust_core::world::Shift;
use thrust_core::{Error, Result};
use thrust_physics::Place;
use thrust_reflect::reflect;

const IDLE: usize = 0;
const MOVING: usize = 1;
const FLYING: usize = 2;
const CROUCHED: usize = 3;
const GATHER: f32 = 0.75;
const COYOTE: f32 = 0.1;
const BUFFER: f32 = 0.12;
const FIRMNESS: f32 = 16.0;
const DEEPEST: f32 = 0.32;
const STEEPEST: [f32; 2] = [-1.2, 1.3];

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub walk: f32,
    pub run: f32,
    pub jump: f32,
    pub gravity: f32,
    pub grip: f32,
    pub steering: f32,
    pub turning: f32,
    pub pivot: Vec3,
    pub distance: f32,
    pub hard_landing: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            walk: WALK.speed,
            run: RUN.speed,
            jump: 4.6,
            gravity: 12.5,
            grip: 11.0,
            steering: 2.5,
            turning: 11.0,
            pivot: vec3(-0.3, 1.5, 0.0),
            distance: 3.3,
            hard_landing: 11.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub walk: Vec2,
    pub look: Vec2,
    pub run: bool,
    pub jump: bool,
}

impl Input {
    pub fn toward(wish: Vec3, view: f32, settings: &Settings) -> Self {
        let speed = vec2(wish.x, wish.z).length();
        let run = speed > settings.walk * 1.05;
        let full = if run { settings.run } else { settings.walk };
        let seen = Quat::from_rotation_y(-view) * wish / full.max(1e-3);
        Self {
            walk: vec2(-seen.x, seen.z).clamp_length_max(1.0),
            run,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Contact {
    pub feet: Vec3,
    pub velocity: Vec3,
    pub grounded: bool,
}

pub type Footing<'a> = &'a mut dyn FnMut(Vec3) -> Option<Ground>;

pub struct Around<'a> {
    pub ground: Footing<'a>,
    pub free_way: &'a mut dyn FnMut(Vec3, Vec3) -> f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Outcome {
    pub velocity: Vec3,
    pub eye: Vec3,
    pub forward: Vec3,
    pub jumped: bool,
    pub landed: Option<f32>,
    pub falls: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub yaw: f32,
    pub look: Vec2,
    pub velocity: Vec3,
    pub flight: f32,
    pub wish: f32,
    pub state: u32,
    pub phase: f32,
    pub dip: Vec2,
    pub pivot: Vec3,
    pub distance: f32,
    pub down: bool,
    pub started: bool,
    pub rising: f32,
}

reflect!(struct Memory { yaw, look, velocity, flight, wish, state, phase, dip, pivot, distance, down, started, rising });

pub struct Character {
    pub settings: Settings,
    pub memory: Memory,
    skeleton: Skeleton,
    body: Body,
    clips: [Clip; 6],
    player: Player,
    stance: Stance,
    gaze: Gaze,
    pose: Pose,
    feet: Vec3,
    matrices: Vec<Affine3A>,
    places: [Vec<Place>; 2],
    turns: Vec<Quat>,
}

fn nearer(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

fn eased(rate: f32, delta: f32) -> f32 {
    1.0 - (-rate * delta).exp()
}

fn ahead(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch) * Vec3::Z
}

impl Character {
    pub fn new(mannequin: &Mannequin, settings: Settings) -> Result<Self> {
        let skeleton = mannequin.skeleton.clone();
        let body = Body::of(&skeleton)?;
        let clips = [
            body.idle(&skeleton),
            body.stride(&skeleton, &WALK),
            body.stride(&skeleton, &RUN),
            body.airborne(&skeleton, true),
            body.airborne(&skeleton, false),
            body.crouch(&skeleton),
        ];
        let state = |motion| State {
            motion,
            speed: 1.0,
            looped: true,
        };
        let states = vec![
            state(Motion::Clip(0)),
            state(Motion::Line(vec![(WALK.speed, 1), (RUN.speed, 2)])),
            state(Motion::Line(vec![(-2.5, 4), (2.0, 3)])),
            state(Motion::Clip(5)),
        ];
        let steps = [(1, WALK.duration), (2, RUN.duration)];
        let cues = steps.into_iter().flat_map(|(clip, duration)| {
            [(0.03, LEFT_STEP), (0.53, RIGHT_STEP)].map(|(share, name)| Cue {
                clip,
                time: share * duration,
                name,
            })
        });
        let shares = [
            (body.spine, 0.15),
            (body.chest, 0.15),
            (body.neck, 0.3),
            (body.head, 0.4),
        ];
        let mut gaze = Gaze::new(&skeleton, &shares, Vec3::Z)
            .ok_or_else(|| Error::new("character.gaze", "the skeleton has no head"))?;
        gaze.widest = 1.1;
        let joints = skeleton.joints.len();
        let rest: Vec<Place> = vec![(Quat::IDENTITY, Vec3::ZERO); joints];
        Ok(Self {
            memory: Memory {
                distance: settings.distance,
                look: vec2(0.0, -0.16),
                ..Memory::default()
            },
            settings,
            player: Player::new(&skeleton, states, cues.collect(), None),
            stance: Stance::new(&skeleton, body.hips, &body.legs),
            gaze,
            pose: Pose::rest(&skeleton),
            feet: Vec3::ZERO,
            matrices: vec![Affine3A::IDENTITY; skeleton.binds.len()],
            places: [rest.clone(), rest],
            turns: vec![Quat::IDENTITY; joints],
            skeleton,
            body,
            clips,
        })
    }

    pub fn restore(&mut self, memory: Memory) {
        self.player.start(memory.state as usize, 0.0, memory.phase);
        self.stance.reset();
        self.memory = memory;
    }

    pub fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        self.feet -= way;
        self.memory.pivot -= way;
        for place in self.places.iter_mut().flatten() {
            place.1 -= way;
        }
    }

    pub fn place(&self) -> Affine3A {
        Affine3A::from_rotation_translation(Quat::from_rotation_y(self.memory.yaw), self.feet)
    }

    pub fn matrices(&self) -> &[Affine3A] {
        &self.matrices
    }

    pub fn joint(&self, joint: usize) -> Affine3A {
        self.place() * self.pose.joint(joint).copied().unwrap_or_default()
    }

    pub fn places(&self) -> [&[Place]; 2] {
        [&self.places[0], &self.places[1]]
    }

    pub fn turns(&self) -> &[Quat] {
        &self.turns
    }

    pub fn step(
        &mut self,
        input: &Input,
        contact: &Contact,
        delta: f32,
        around: &mut Around<'_>,
        mut heard: impl FnMut(u32),
    ) -> Outcome {
        self.turn_view(input);
        self.feet = contact.feet;
        let mut outcome = Outcome::default();
        let lands = contact.grounded && self.memory.flight > 0.0;
        if lands {
            let speed = -self.memory.velocity.y;
            if speed > 1.5 {
                outcome.landed = Some(speed);
                self.memory.dip.y = -(speed * 0.55).min(4.0);
            }
            outcome.falls = speed > self.settings.hard_landing;
        }
        self.drive(input, contact, delta, &mut outcome);
        self.animate(contact, delta, around, &mut heard);
        self.film(delta, around, &mut outcome);
        outcome.velocity = self.memory.velocity;
        outcome
    }

    fn turn_view(&mut self, input: &Input) {
        let look = &mut self.memory.look;
        look.x = nearer(0.0, look.x + input.look.x);
        look.y = (look.y + input.look.y).clamp(STEEPEST[0], STEEPEST[1]);
    }

    fn drive(&mut self, input: &Input, contact: &Contact, delta: f32, outcome: &mut Outcome) {
        let settings = &self.settings;
        let memory = &mut self.memory;
        memory.rising = (memory.rising - delta).max(0.0);
        let free = f32::from(u8::from(memory.rising == 0.0));
        let wish = input.walk.clamp_length_max(1.0) * free;
        let speed = if input.run { settings.run } else { settings.walk };
        let wish = Quat::from_rotation_y(memory.look.x) * vec3(-wish.x, 0.0, wish.y) * speed;
        memory.flight = if contact.grounded {
            0.0
        } else {
            memory.flight + delta
        };
        memory.wish = if input.jump && free > 0.0 {
            BUFFER
        } else {
            (memory.wish - delta).max(0.0)
        };
        let real = contact.velocity;
        let mut flat = vec3(memory.velocity.x, 0.0, memory.velocity.z);
        let blocked = vec2(real.x, real.z).length() + 0.3 < flat.length();
        if blocked && memory.started {
            flat = flat.lerp(vec3(real.x, 0.0, real.z), eased(10.0, delta));
        }
        let rate = if contact.grounded {
            settings.grip
        } else {
            settings.steering
        };
        flat = flat.lerp(wish, eased(rate, delta));
        let mut fall = if contact.grounded {
            -1.0
        } else {
            (memory.velocity.y - settings.gravity * delta).max(-40.0)
        };
        if !contact.grounded && real.y.abs() < 0.05 && memory.velocity.y > 1.0 && memory.flight > 0.05 {
            fall = 0.0;
        }
        if memory.wish > 0.0 && memory.flight < COYOTE && memory.velocity.y < 1.0 {
            fall = settings.jump;
            memory.wish = 0.0;
            memory.flight = COYOTE;
            outcome.jumped = true;
        }
        memory.velocity = flat + Vec3::Y * fall;
        if wish.length() > 0.1 {
            let turn = nearer(memory.yaw, wish.x.atan2(wish.z));
            memory.yaw = nearer(0.0, memory.yaw + turn * eased(settings.turning, delta));
        }
        memory.started = true;
    }

    fn animate(
        &mut self,
        contact: &Contact,
        delta: f32,
        around: &mut Around<'_>,
        heard: &mut impl FnMut(u32),
    ) {
        let velocity = self.memory.velocity;
        let speed = vec2(velocity.x, velocity.z).length();
        let flies = self.memory.flight > 0.12 || velocity.y > 1.0;
        let state = self.player.state();
        let mut rate = 1.0;
        if self.memory.rising > 0.0 {
            self.player.go(CROUCHED, 0.2);
        } else if flies {
            self.player.aim(vec2(velocity.y, 0.0));
            self.player.go(FLYING, 0.16);
        } else if speed > if state == MOVING { 0.25 } else { 0.4 } {
            let share = ((speed - WALK.speed) / (RUN.speed - WALK.speed)).clamp(0.0, 1.0);
            let between = |walk: f32, run: f32| walk + (run - walk) * share;
            let stride = between(WALK.speed * WALK.duration, RUN.speed * RUN.duration);
            let natural = stride / between(WALK.duration, RUN.duration);
            rate = (speed / natural).clamp(0.45, 1.5);
            self.player.aim(vec2(speed, 0.0));
            self.player.go(MOVING, if state == FLYING { 0.18 } else { 0.22 });
        } else {
            let slow = state == CROUCHED;
            self.player.go(IDLE, if slow { 0.6 } else { 0.28 });
        }
        let (skeleton, pose) = (&self.skeleton, &mut self.pose);
        self.player
            .advance(skeleton, &self.clips, delta * rate, pose, &mut *heard);
        self.memory.state = self.player.state() as u32;
        self.memory.phase = self.player.phase();
        let turned = Quat::from_rotation_y(self.memory.yaw);
        if !flies {
            let feet = contact.feet;
            pose.stand(skeleton, &mut self.stance, delta, |foot| {
                let found = (around.ground)(feet + turned * foot)?;
                Some(Ground {
                    height: found.height - feet.y,
                    normal: turned.inverse() * found.normal,
                })
            });
        } else {
            self.stance.reset();
        }
        self.sink(delta, flies);
        let view = turned.inverse() * ahead(self.memory.look.x, self.memory.look.y * 0.5);
        if view.z > -0.2 {
            let weight = ((view.z + 0.2) / 0.5).min(1.0) * 0.7;
            let head = self.pose.joint(self.body.head).copied().unwrap_or_default();
            let target = Vec3::from(head.translation) + view * 5.0;
            self.pose.look(&self.skeleton, &self.gaze, target, weight);
        }
        self.publish();
    }

    fn sink(&mut self, delta: f32, flies: bool) {
        let dip = &mut self.memory.dip;
        let pull = FIRMNESS * FIRMNESS;
        dip.y = (dip.y - dip.x * pull * delta) / (1.0 + 2.0 * FIRMNESS * delta + pull * delta * delta);
        dip.x = (dip.x + dip.y * delta).clamp(-DEEPEST, 0.02);
        if flies || dip.x > -1e-3 {
            return;
        }
        let ankles = self.body.legs.map(|leg| {
            let joint = leg.joints()[2];
            let place = self.pose.joint(joint).copied().unwrap_or_default().translation;
            (Vec3::from(place), self.pose.turn(&self.skeleton, joint))
        });
        self.pose.joints[self.body.hips].position.y += dip.x;
        let spine = &mut self.pose.joints[self.body.spine].rotation;
        *spine = Quat::from_rotation_x(-dip.x * 1.6) * *spine;
        for (leg, (place, turn)) in self.body.legs.iter().zip(ankles) {
            let goal = Goal {
                turn: Some(turn),
                ..Goal::at(place)
            };
            self.pose.reach(&self.skeleton, leg, &goal);
        }
    }

    fn publish(&mut self) {
        self.pose.matrices(&self.skeleton, &mut self.matrices);
        self.places.swap(0, 1);
        for joint in 0..self.turns.len() {
            let (_, turn, place) = self.joint(joint).to_scale_rotation_translation();
            self.places[0][joint] = (turn, place);
            self.turns[joint] = turn;
        }
    }

    fn film(&mut self, delta: f32, around: &mut Around<'_>, outcome: &mut Outcome) {
        let (settings, memory) = (&self.settings, &mut self.memory);
        let down = memory.down;
        let base = if down {
            self.places[0][self.body.hips].1 - Vec3::Y * 0.7
        } else {
            self.feet
        };
        if memory.pivot.distance_squared(base) > 9.0 {
            memory.pivot = base;
        }
        let share = vec3(eased(24.0, delta), eased(9.0, delta), eased(24.0, delta));
        memory.pivot += (base - memory.pivot) * share;
        let forward = ahead(memory.look.x, memory.look.y);
        let side = Quat::from_rotation_y(memory.look.x);
        let center = memory.pivot + Vec3::Y * settings.pivot.y;
        let aside = side * vec3(settings.pivot.x, 0.0, settings.pivot.z);
        let shoulder = center + aside * (around.free_way)(center, center + aside);
        let back = shoulder - forward * settings.distance;
        let free = (around.free_way)(shoulder, back) * settings.distance;
        memory.distance = if free < memory.distance {
            free
        } else {
            memory.distance + (free - memory.distance) * eased(4.0, delta)
        };
        outcome.eye = shoulder - forward * memory.distance;
        outcome.forward = forward;
    }

    pub fn fall(&mut self) {
        self.memory.down = true;
    }

    pub fn lie(&mut self, input: &Input, places: &[Place], delta: f32, around: &mut Around<'_>) -> Outcome {
        self.turn_view(input);
        self.memory.velocity = Vec3::ZERO;
        let back = self.place().inverse();
        let turn = Quat::from_rotation_y(-self.memory.yaw);
        for (joint, place) in places.iter().enumerate() {
            self.pose.put(
                &self.skeleton,
                joint,
                back.transform_point3(place.1),
                turn * place.0,
            );
        }
        self.publish();
        let mut outcome = Outcome::default();
        self.film(delta, around, &mut outcome);
        outcome
    }

    pub fn rise(&mut self, feet: Vec3) {
        let hips = self.places[0][self.body.hips].1;
        let shift = Quat::from_rotation_y(-self.memory.yaw) * (feet - self.feet);
        self.pose.joints[self.body.hips].position -= shift;
        self.feet = feet;
        self.player.resume(&self.pose, CROUCHED, GATHER);
        self.stance.reset();
        self.memory = Memory {
            down: false,
            dip: Vec2::ZERO,
            velocity: Vec3::ZERO,
            flight: 0.0,
            rising: GATHER,
            pivot: hips - Vec3::Y * 0.7,
            ..self.memory.clone()
        };
    }
}

#[cfg(test)]
mod tests;
