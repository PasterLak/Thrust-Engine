use super::{BodyDesc, RigidBodies, STEP, Shape, groups, vector};
use rapier3d::prelude::{Group, MassProperties, QueryFilter, Ray, RigidBody, RigidBodyHandle};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};

const PEAK_ANGLE: f32 = 0.12;
const SLIDING: f32 = 0.8;
const SLIDES_FROM: f32 = 0.5;
const SHARE: f32 = 0.8;
const STICKS: [f32; 2] = [0.5, 2.5];
const ROLLING: f32 = 0.012;
const STEER_RATE: f32 = 2.4;
const STEER_ROOM: f32 = 0.06;
const REVERSE_SHARE: f32 = 0.5;
const FASTEST_REVERSE: f32 = 9.0;
const TURNS_BACK: f32 = 1.0;
const PARKED: f32 = 0.4;
const STOP_STIFFNESS: f32 = 4.0;
const FLATTEST: f32 = 0.3;
const FREE_SPIN: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct WheelDesc {
    pub mount: Vec3,
    pub radius: f32,
    pub travel: f32,
    pub steers: bool,
    pub driven: bool,
    pub handbrake: bool,
}

#[derive(Clone, Copy)]
pub struct VehicleDesc<'a> {
    pub shape: &'a Shape,
    pub body: BodyDesc,
    pub center: Vec3,
    pub wheels: &'a [WheelDesc],
    pub sag: f32,
    pub damping: f32,
    pub grip: f32,
    pub force: f32,
    pub power: f32,
    pub fastest: f32,
    pub brake: f32,
    pub steering: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Controls {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub handbrake: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct WheelState {
    pub place: Affine3A,
    pub ground: Option<Vec3>,
    pub slide: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Touch {
    point: Vec3,
    normal: Vec3,
    deep: f32,
    moves: Vec3,
    other: Option<RigidBodyHandle>,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Wheel {
    desc: WheelDesc,
    length: [f32; 2],
    turn: f32,
    spin: f32,
    angle: f32,
    touch: Option<Touch>,
    slide: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Vehicle {
    body: usize,
    wheels: Vec<Wheel>,
    controls: Controls,
    steer: f32,
    base: f32,
    share: f32,
    sag: f32,
    damping: f32,
    grip: f32,
    force: f32,
    power: f32,
    fastest: f32,
    brake: f32,
    steering: f32,
}

#[derive(Clone)]
struct Push {
    drive: f32,
    brake: f32,
    locked: bool,
    grip: f32,
    share: f32,
}

fn vec(value: rapier3d::prelude::Vector) -> Vec3 {
    Vec3::from_array(value.to_array())
}

fn ramp(from: f32, to: f32, value: f32) -> f32 {
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

fn side_share(along: f32, across: f32) -> f32 {
    let angle = across.abs().atan2(along.abs().max(0.5));
    let held = if angle < PEAK_ANGLE {
        let part = angle / PEAK_ANGLE;
        part * (2.0 - part)
    } else {
        1.0 - (1.0 - SLIDING) * ramp(PEAK_ANGLE, SLIDES_FROM, angle)
    };
    held.max(1.0 - ramp(STICKS[0], STICKS[1], along.hypot(across)))
}

fn tyre(push: &Push, load: f32, along: f32, across: f32) -> (Vec3, f32) {
    let most = push.grip * load * STEP;
    let stop = -along * push.share * SHARE;
    let braked = stop.clamp(-push.brake * STEP, push.brake * STEP);
    let locked = push.locked || push.brake * STEP > most && stop.abs() > most;
    let mut forward = braked + push.drive * STEP;
    let wanted = -across * push.share * SHARE;
    let limit = most * side_share(along, across);
    let mut side = wanted.clamp(-limit, limit);
    if locked {
        (forward, side) = (stop, wanted);
    }
    let asked = forward.hypot(side);
    let given = if asked > most {
        if locked { most * SLIDING } else { most }
    } else {
        asked
    };
    let scale = given / asked.max(1e-6);
    let slips = asked > most || across.abs().atan2(along.abs().max(2.0)) > 2.0 * PEAK_ANGLE;
    let slide = if slips {
        ramp(0.3, 6.0, across.abs().max(if locked { along.abs() } else { 0.0 })).max(ramp(
            1.0,
            3.0,
            asked / most.max(1e-6),
        ))
    } else {
        0.0
    };
    (vec3(side * scale, 0.0, forward * scale), slide)
}

impl Vehicle {
    fn engine(&self, speed: f32) -> (f32, f32) {
        let throttle = self.controls.throttle.clamp(-1.0, 1.0);
        let braked = self.controls.brake.clamp(0.0, 1.0) * self.brake;
        if throttle * speed < 0.0 && speed.abs() > TURNS_BACK {
            return (0.0, braked.max(throttle.abs() * self.brake));
        }
        if throttle == 0.0 {
            let parked = if speed.abs() < PARKED { self.brake } else { 0.0 };
            return (0.0, braked.max(parked));
        }
        let most = self.force.min(self.power / speed.abs().max(1.0));
        let force = if throttle > 0.0 {
            throttle * most
        } else {
            throttle * most * REVERSE_SHARE * ramp(FASTEST_REVERSE, FASTEST_REVERSE - 1.0, -speed)
        };
        (force, braked)
    }

    fn turn_wheels(&mut self, speed: f32, pull: f32) {
        let safe = (self.base * self.grip * pull / (speed * speed).max(1.0)).atan() + STEER_ROOM;
        let goal = self.controls.steer.clamp(-1.0, 1.0) * self.steering.min(safe);
        let step = STEER_RATE * STEP;
        self.steer += (goal - self.steer).clamp(-step, step);
    }

    fn roll(
        &mut self,
        state: &mut RigidBody,
        others: &mut [(RigidBodyHandle, Vec3, Vec3); 8],
        pull: Vec3,
    ) -> usize {
        let rotation = Quat::from_array(state.rotation().to_array());
        let (up, ahead) = (rotation * Vec3::Y, rotation * Vec3::NEG_Z);
        let speed = vec(state.linvel()).dot(ahead);
        let weight = pull.length();
        self.turn_wheels(speed, weight);
        let [moves, turns, middle] = [state.linvel(), state.angvel(), state.center_of_mass()].map(vec);
        let (engine, brake) = self.engine(speed);
        let count = self.wheels.len().max(1) as f32;
        let driven = self
            .wheels
            .iter()
            .filter(|wheel| wheel.desc.driven)
            .count()
            .max(1) as f32;
        let mut pushed = 0;
        for wheel in &mut self.wheels {
            let desc = wheel.desc;
            wheel.turn = if desc.steers { self.steer } else { 0.0 };
            let locked = desc.handbrake && self.controls.handbrake;
            let drive = if desc.driven && !locked {
                engine / driven
            } else {
                0.0
            };
            let Some(touch) = &wheel.touch else {
                let goal = if drive == 0.0 {
                    wheel.spin
                } else {
                    drive.signum() * FREE_SPIN
                };
                wheel.spin += (goal - wheel.spin) * (3.0 * STEP);
                wheel.slide = 0.0;
                continue;
            };
            let stiffness = self.share * weight / (self.sag * desc.travel);
            let velocity = moves + turns.cross(touch.point - middle) - touch.moves;
            let closing = -velocity.dot(touch.normal);
            let sprung = (desc.travel - wheel.length[1]) * stiffness;
            let slowed = closing * 2.0 * self.damping * (stiffness * self.share).sqrt();
            let stopped = touch.deep * stiffness * STOP_STIFFNESS;
            let load = (sprung + slowed + stopped).max(0.0) * up.dot(touch.normal);
            let heading = Quat::from_axis_angle(up, wheel.turn) * ahead;
            let across = heading.cross(touch.normal).normalize_or_zero();
            let along = touch.normal.cross(across);
            let push = Push {
                drive,
                brake: brake / count + load * ROLLING,
                locked,
                grip: self.grip,
                share: self.share,
            };
            let forward = velocity.dot(along);
            let coming = velocity + pull * STEP;
            let (impulse, slide) = tyre(&push, load, coming.dot(along), coming.dot(across));
            let whole = touch.normal * (load * STEP) + across * impulse.x + along * impulse.z;
            state.apply_impulse_at_point(vector(whole), vector(touch.point), false);
            if let (Some(other), Some(slot)) = (touch.other, others.get_mut(pushed)) {
                *slot = (other, touch.point, -whole);
                pushed += 1;
            }
            let rolling = forward / desc.radius;
            wheel.slide = slide;
            wheel.spin = if locked {
                0.0
            } else if drive != 0.0 && slide > 0.0 {
                rolling + drive.signum() * slide * FREE_SPIN * 0.5
            } else {
                rolling
            };
        }
        let velocity = state.linvel();
        let thick = self.power / self.fastest.powi(3).max(1.0);
        let slower = velocity * (-thick * velocity.length() * STEP);
        state.apply_impulse(slower, false);
        pushed
    }
}

impl RigidBodies {
    pub fn add_vehicle(&mut self, desc: &VehicleDesc<'_>) -> usize {
        let body = self.add(desc.shape, desc.body);
        self.bodies[body].swift = true;
        let handle = self.bodies[body].handle;
        let whole = desc.shape.shape.mass_properties(1.0);
        let scale = desc.body.mass * whole.inv_mass;
        let inertia = whole.principal_inertia() * scale;
        let center = vector(desc.center - desc.shape.center);
        let heavy = MassProperties::with_principal_inertia_frame(
            center,
            desc.body.mass,
            inertia,
            whole.principal_inertia_local_frame,
        );
        let colliders = self
            .world
            .bodies
            .get(handle)
            .map(|state| state.colliders().to_vec());
        for collider in colliders.into_iter().flatten() {
            if let Some(collider) = self.world.colliders.get_mut(collider) {
                collider.set_mass_properties(heavy);
            }
        }
        let ends = desc.wheels.iter().map(|wheel| wheel.mount.z);
        let [front, rear] = [
            ends.clone().fold(f32::MAX, f32::min),
            ends.fold(f32::MIN, f32::max),
        ];
        let wheels = desc.wheels.iter().map(|wheel| Wheel {
            desc: *wheel,
            length: [wheel.travel * (1.0 - desc.sag); 2],
            turn: 0.0,
            spin: 0.0,
            angle: 0.0,
            touch: None,
            slide: 0.0,
        });
        self.vehicles.push(Vehicle {
            body,
            wheels: wheels.collect(),
            controls: Controls::default(),
            steer: 0.0,
            base: (rear - front).max(0.1),
            share: desc.body.mass / desc.wheels.len().max(1) as f32,
            sag: desc.sag.clamp(0.05, 0.95),
            damping: desc.damping,
            grip: desc.grip,
            force: desc.force,
            power: desc.power,
            fastest: desc.fastest,
            brake: desc.brake,
            steering: desc.steering,
        });
        self.release(body, Vec3::ZERO, Vec3::ZERO);
        self.changed = true;
        self.vehicles.len() - 1
    }

    pub fn drive(&mut self, vehicle: usize, controls: Controls) {
        let vehicle = &mut self.vehicles[vehicle];
        if vehicle.controls == controls {
            return;
        }
        vehicle.controls = controls;
        if let Some(state) = self.world.bodies.get_mut(self.bodies[vehicle.body].handle) {
            state.wake_up(true);
        }
        self.changed = true;
    }

    pub fn vehicle_body(&self, vehicle: usize) -> usize {
        self.vehicles[vehicle].body
    }

    pub fn vehicle_speed(&self, vehicle: usize) -> f32 {
        let body = self.vehicles[vehicle].body;
        self.velocity(body).dot(self.bodies[body].now.0 * Vec3::NEG_Z)
    }

    pub fn wheels(&self, vehicle: usize) -> impl Iterator<Item = WheelState> {
        let vehicle = &self.vehicles[vehicle];
        let body = self.shown(vehicle.body);
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        vehicle.wheels.iter().map(move |wheel| {
            let [before, now] = wheel.length;
            let hang = wheel.desc.mount - Vec3::Y * (before + (now - before) * blend);
            let turn = Quat::from_rotation_y(wheel.turn) * Quat::from_rotation_x(-wheel.angle);
            WheelState {
                place: body * Affine3A::from_rotation_translation(turn, hang),
                ground: wheel.touch.as_ref().map(|touch| touch.point),
                slide: wheel.slide,
            }
        })
    }

    pub(super) fn roll_vehicles(&mut self) {
        let mut vehicles = std::mem::take(&mut self.vehicles);
        let pull = self.pull;
        for vehicle in &mut vehicles {
            let handle = self.bodies[vehicle.body].handle;
            let Some(state) = self.world.bodies.get(handle) else {
                continue;
            };
            if state.is_sleeping() || !state.is_enabled() || self.bodies[vehicle.body].held.is_some() {
                continue;
            }
            self.feel_ground(vehicle, handle);
            let mut others = [(handle, Vec3::ZERO, Vec3::ZERO); 8];
            let Some(state) = self.world.bodies.get_mut(handle) else {
                continue;
            };
            let count = vehicle.roll(state, &mut others, pull);
            for (other, point, impulse) in &others[..count] {
                if let Some(state) = self
                    .world
                    .bodies
                    .get_mut(*other)
                    .filter(|state| state.is_dynamic())
                {
                    state.apply_impulse_at_point(vector(*impulse), vector(*point), true);
                }
            }
        }
        self.vehicles = vehicles;
    }

    fn feel_ground(&self, vehicle: &mut Vehicle, handle: RigidBodyHandle) {
        let Some(state) = self.world.bodies.get(handle) else {
            return;
        };
        let rotation = Quat::from_array(state.rotation().to_array());
        let corner = vec(state.translation()) - rotation * self.bodies[vehicle.body].center;
        let down = rotation * Vec3::NEG_Y;
        let filter = QueryFilter::default()
            .groups(groups(Group::ALL, super::REST))
            .exclude_rigid_body(handle);
        let seen = self.world.query_pipeline_with_filter(filter);
        for wheel in &mut vehicle.wheels {
            let (radius, travel) = (wheel.desc.radius, wheel.desc.travel);
            let from = corner + rotation * wheel.desc.mount;
            let ray = Ray::new(vector(from), vector(down));
            let hit = seen.cast_ray_and_get_normal(&ray, radius + travel, true);
            let hit = hit.map(|(collider, hit)| (collider, hit.time_of_impact, vec(hit.normal)));
            let hit = hit.filter(|(_, _, normal)| normal.dot(down) < -FLATTEST);
            let distance = hit.map_or(radius + travel, |(_, distance, _)| distance);
            wheel.length = [wheel.length[1], (distance - radius).clamp(0.0, travel)];
            wheel.angle = (wheel.angle + wheel.spin * STEP) % std::f32::consts::TAU;
            wheel.touch = hit.map(|(collider, distance, normal)| {
                let point = from + down * distance;
                let found = self.world.colliders.get(collider);
                let other = found.and_then(|found| found.parent());
                let below = other.and_then(|other| self.world.bodies.get(other));
                Touch {
                    point,
                    normal,
                    deep: (radius - distance).max(0.0),
                    moves: below.map_or(Vec3::ZERO, |state| vec(state.velocity_at_point(vector(point)))),
                    other,
                }
            });
        }
    }
}

#[cfg(test)]
mod tests;
