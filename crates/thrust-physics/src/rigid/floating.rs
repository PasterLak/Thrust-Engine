use super::{Body, RigidBodies, STEP, vector};
use crate::{Swell, SwellDesc};
use rapier3d::prelude::RigidBody;
use thrust_core::math::{Mat3, Quat, Vec3, vec2, vec3};

const WATER_DRAG: f32 = 2.2;
pub(super) const SLOW: f32 = 0.15;
pub(super) const SLOW_TURN: f32 = 1.0;
pub(super) const SETTLING: f32 = 0.9;
const SWELL_DRAG: Vec3 = Vec3::new(WATER_DRAG, 8.0, WATER_DRAG);
const EIGHTH: f32 = 0.125;
const THINNEST: f32 = 0.01;
const DRY: f32 = 0.05;
const SPLASHING: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Dip {
    pub body: usize,
    pub place: Vec3,
    pub speed: Vec3,
    pub radius: f32,
}

fn drift(state: &mut RigidBody, body: &Body, swell: &Swell, level: f32, pull: Vec3) {
    let bounds = body.shape.compute_local_aabb();
    let middle = Vec3::from_array(bounds.center().to_array());
    let half = Vec3::from_array(bounds.half_extents().to_array()) * 0.5;
    let place = state.position();
    let turn = Mat3::from_quat(Quat::from_array(place.rotation.to_array()));
    let center = Vec3::from_array(place.translation.to_array());
    let tall = (turn.row(1).abs().dot(half)).max(THINNEST);
    let share = state.mass() * EIGHTH * STEP;
    let (speed, spin) = (state.linvel(), state.angvel());
    let (speed, spin) = (
        Vec3::from_array(speed.to_array()),
        Vec3::from_array(spin.to_array()),
    );
    let weight = Vec3::from_array(state.center_of_mass().to_array());
    for corner in 0..8 {
        let side = |bit: u32| if corner >> bit & 1 == 0 { -1.0 } else { 1.0 };
        let point = center + turn * (middle + half * vec3(side(0), side(1), side(2)));
        let wave = swell.at(vec2(point.x, point.z));
        let deep = ((level + wave.height - point.y) / (2.0 * tall) + 0.5).clamp(0.0, 1.0);
        if deep > 0.0 {
            let own = speed + spin.cross(point - weight);
            let push = (wave.speed - own) * SWELL_DRAG - pull * body.buoyancy;
            state.apply_impulse_at_point(vector(push * (share * deep)), vector(point), true);
        }
    }
}

impl Body {
    fn dip(&self, body: usize, speed: Vec3) -> Dip {
        let half = self.shape.compute_local_aabb().half_extents().to_array();
        Dip {
            body,
            place: self.now.1,
            speed,
            radius: Vec3::from_array(half).min_element(),
        }
    }

    fn meet(&mut self, body: usize, state: &RigidBody, level: f32) -> Option<Dip> {
        let above = state.translation().y - self.reach - level;
        let speed = Vec3::from_array(state.linvel().to_array());
        let entered = !self.wet && above < 0.0;
        self.wet = above < if self.wet { DRY } else { 0.0 };
        (entered && speed.length() > SPLASHING).then(|| self.dip(body, speed))
    }

    fn rides(&self, level: f32) -> bool {
        self.buoyancy > 0.0 && (level - self.now.1.y).abs() < self.reach
    }
}

impl RigidBodies {
    pub(super) fn swell_rests(&self) -> bool {
        let level = self.swell.as_ref().and(self.surroundings.water);
        level.is_none_or(|level| {
            !self
                .bodies
                .iter()
                .any(|body| body.held.is_none() && body.rides(level))
        })
    }

    pub fn set_swell(&mut self, desc: Option<SwellDesc>) {
        match (desc, &mut self.swell) {
            (Some(desc), Some(swell)) => swell.change(desc),
            (desc, swell) => *swell = desc.map(Swell::new),
        }
        self.changed = true;
    }

    pub fn swell(&self) -> Option<&Swell> {
        self.swell.as_ref()
    }

    pub fn swell_mut(&mut self) -> Option<&mut Swell> {
        self.swell.as_mut()
    }

    pub fn dips(&self) -> &[Dip] {
        &self.dips
    }

    pub fn afloat(&self) -> impl Iterator<Item = Dip> {
        let level = self.surroundings.water.unwrap_or(f32::NEG_INFINITY);
        let bodies = self.bodies.iter().enumerate();
        let near = bodies.filter(move |(_, body)| body.wet && level - body.now.1.y < body.reach);
        near.map(|(index, body)| body.dip(index, (body.now.1 - body.before.1) / STEP))
    }

    pub(super) fn float(&mut self) {
        let water = self.surroundings.water;
        let mut swell = self.swell.as_mut().zip(water);
        if let Some((swell, _)) = &mut swell {
            swell.go(swell.time() + f64::from(STEP));
        }
        for (index, body) in self.bodies.iter_mut().enumerate() {
            let rides = |body: &Body| swell.as_ref().is_some_and(|(_, level)| body.rides(*level));
            let fastest = self.surroundings.fastest;
            let changes = |state: &RigidBody| {
                let hurried = !body.swift && state.linvel().length() > fastest;
                !state.is_fixed()
                    && (!state.is_sleeping() || rides(body))
                    && (water.is_some() || body.limp || hurried)
            };
            if body.held.is_some() || !self.world.bodies.get(body.handle).is_some_and(changes) {
                continue;
            }
            let Some(state) = self.world.bodies.get_mut(body.handle) else {
                continue;
            };
            let height = state.translation().y;
            if state.is_sleeping() {
                state.wake_up(true);
            }
            let speed = state.linvel().length();
            if speed > self.surroundings.fastest && !body.swift {
                let slower = state.linvel() * (self.surroundings.fastest / speed);
                state.set_linvel(slower, false);
            }
            if body.limp && speed < SLOW && state.angvel().length() < SLOW_TURN {
                state.set_linvel(state.linvel() * SETTLING, false);
                state.set_angvel(state.angvel() * SETTLING, false);
            }
            let Some(water) = water else {
                continue;
            };
            if let Some((swell, level)) = &swell {
                self.dips.extend(body.meet(index, state, *level));
                if height - body.reach < level + swell.highest() {
                    drift(state, body, swell, *level, self.pull);
                }
                continue;
            }
            self.dips.extend(body.meet(index, state, water));
            let deep = ((body.reach + water - height) / (2.0 * body.reach)).clamp(0.0, 1.0);
            if deep > 0.0 {
                let mass = state.mass();
                let lift = vector(self.pull * -(mass * body.buoyancy * deep * STEP));
                let slow = 1.0 - (WATER_DRAG * deep * STEP).min(1.0);
                state.apply_impulse(lift, false);
                state.set_linvel(state.linvel() * slow, false);
                state.set_angvel(state.angvel() * slow, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BodyDesc, Shape, Surroundings};
    use thrust_core::math::{Affine3A, Vec2};

    const FRAME: f32 = 1.0 / 60.0;

    fn raft(half: Vec3, wind: f32) -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.surround(Surroundings {
            water: Some(2.0),
            ..Surroundings::default()
        });
        bodies.set_swell(Some(SwellDesc {
            wind,
            ..SwellDesc::default()
        }));
        let corner = |index: usize| {
            let side = |bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
            half * vec3(side(0), side(1), side(2))
        };
        let shape = Shape::hull((0..8).map(corner)).unwrap();
        bodies.add(
            &shape,
            BodyDesc {
                rotation: Quat::from_rotation_x(0.3),
                position: vec3(3.0, 2.3, -4.0),
                mass: 40.0,
                friction: 0.5,
                bounce: 0.1,
                drag: 0.0,
                buoyancy: 2.0,
            },
        );
        bodies
    }

    fn play(bodies: &mut RigidBodies, frames: usize, mut seen: impl FnMut(&RigidBodies, Affine3A)) {
        let mut place = Affine3A::IDENTITY;
        for _ in 0..frames {
            bodies.advance(FRAME, None, |_, now| place = now);
            seen(bodies, place);
        }
    }

    #[test]
    fn a_thing_splashes_once_when_it_falls_into_water() {
        for wind in [None, Some(0.6)] {
            let mut bodies = raft(Vec3::splat(0.3), 0.6);
            bodies.set_swell(wind.map(|wind| SwellDesc {
                wind,
                ..SwellDesc::default()
            }));
            bodies.put(0, Quat::IDENTITY, vec3(0.0, 4.0, 0.0));
            bodies.release(0, Vec3::ZERO, Vec3::ZERO);
            let mut seen = Vec::new();
            play(&mut bodies, 600, |bodies, _| {
                seen.extend_from_slice(bodies.dips())
            });
            assert_eq!(seen.len(), 1, "{seen:?}");
            assert!(seen[0].speed.y < -3.0, "{seen:?}");
        }
    }

    #[test]
    fn a_raft_rides_the_waves_and_leans_with_them() {
        let mut bodies = raft(vec3(1.0, 0.15, 1.0), 1.0);
        play(&mut bodies, 600, |_, _| {});
        let (mut apart, mut waves, mut leaning, mut slope) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        play(&mut bodies, 1800, |bodies, place| {
            let center = place.translation;
            let swell = bodies.swell().unwrap();
            let height = |x: f32, z: f32| swell.at(Vec2::new(center.x + x, center.z + z)).height;
            let wave = height(0.0, 0.0);
            let along = height(0.7, 0.0) - height(-0.7, 0.0);
            let across = height(0.0, 0.7) - height(0.0, -0.7);
            slope = slope.max(vec2(along, across).length() / 1.4);
            apart += (center.y - 2.0 - wave).powi(2);
            waves += wave.powi(2);
            leaning = leaning.max(vec2(place.matrix3.y_axis.x, place.matrix3.y_axis.z).length());
        });
        assert_eq!(bodies.afloat().count(), 1);
        let (apart, waves) = ((apart / 1800.0).sqrt(), (waves / 1800.0).sqrt());
        println!("waves {waves:.3} m, raft off by {apart:.3} m, leaned {leaning:.3}, slope {slope:.3}");
        assert!(waves > 0.05 && apart < waves * 0.4, "{apart} of {waves}");
        assert!(leaning > slope * 0.5 && leaning < slope * 1.8, "{leaning}");
    }
}
