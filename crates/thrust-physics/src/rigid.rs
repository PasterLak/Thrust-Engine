use rapier3d::parry::utils::Array2;
use rapier3d::prelude::{
    ColliderBuilder, Group, InteractionGroups, InteractionTestMode, PhysicsWorld, Pose, RigidBodyBuilder,
    RigidBodyHandle, Rotation, SharedShape, Vector,
};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};

mod barring;
mod breaking;
mod copying;
mod cores;
mod doll;
mod driving;
mod feeling;
mod holding;
mod joints;
mod layers;
mod muscles;
mod quiet;
mod ragdoll;
mod rope;
mod shifting;
mod sinking;
pub(crate) mod soft;
mod solid;
mod tiles;
mod water;
mod zones;

pub use barring::Spot;
pub use breaking::{BreakDesc, Piece, Seam};
pub use doll::{BoneState, Doll, Sets};
pub use driving::{Controls, VehicleDesc, WheelDesc, WheelState};
pub use holding::{Contact, Surroundings};
pub use joints::{JointDesc, JointKind, JointState, Motor};
pub use layers::{EVERY_LAYER, Layers, MOST_LAYERS};
pub use muscles::Bone;
pub use ragdoll::Ragdoll;
pub use rope::{Hold, RopeDesc};
pub use soft::SoftDesc;
pub use solid::SolidGround;
pub use tiles::GroundTiles;
pub use water::{Skin, SkinDesc, WaterDesc};
pub use zones::{Crossing, Visitor};

pub type Place = (Quat, Vec3);

const STEP: f32 = 1.0 / 120.0;
const LONGEST_FRAME: f32 = 1.0 / 20.0;
const HULL_DIRECTIONS: usize = 96;
const GRAVITY: f32 = 9.81;
const WATER_DRAG: f32 = 2.2;
const FASTEST: f32 = 9.0;
const SLOW: f32 = 0.15;
const SLOW_TURN: f32 = 1.0;
const SETTLING: f32 = 0.9;
const WALKER: Group = Group::GROUP_1;
const REST: Group = Group::GROUP_2;

#[derive(Clone)]
pub struct Shape {
    shape: SharedShape,
    center: Vec3,
    reach: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BodyDesc {
    pub rotation: Quat,
    pub position: Vec3,
    pub mass: f32,
    pub friction: f32,
    pub bounce: f32,
    pub drag: f32,
    pub buoyancy: f32,
}

#[derive(Clone)]
pub struct Terrain<'a> {
    pub heights: &'a [f32],
    pub columns: usize,
    pub origin: Vec3,
    pub spacing: f32,
}

#[derive(Clone)]
struct Body {
    handle: RigidBodyHandle,
    before: (Quat, Vec3),
    now: (Quat, Vec3),
    center: Vec3,
    reach: f32,
    buoyancy: f32,
    moving: bool,
    shape: SharedShape,
    held: Option<holding::Held>,
    calm: quiet::Calm,
    limp: bool,
    asleep: bool,
    swift: bool,
}

pub struct RigidBodies {
    world: PhysicsWorld,
    bodies: Vec<Body>,
    walker: RigidBodyHandle,
    walker_lift: f32,
    walker_from: Vec3,
    pending: f32,
    surroundings: Surroundings,
    pushers: Vec<holding::Pusher>,
    walker_size: (f32, f32),
    changed: bool,
    stale: bool,
    shifted: bool,
    pull: Vec3,
    floor: Option<f32>,
    breakables: Vec<breaking::Breakable>,
    vehicles: Vec<driving::Vehicle>,
    softs: Vec<soft::Soft>,
    ropes: Vec<rope::Rope>,
    crossings: rope::Crossings,
    waters: water::Waters,
    joints: joints::Joints,
    zones: zones::Zones,
    crew: cores::Crew,
}

impl Shape {
    pub fn ball(center: Vec3, radius: f32) -> Self {
        Self {
            shape: SharedShape::ball(radius),
            center,
            reach: radius,
        }
    }

    pub fn hull(points: impl Iterator<Item = Vec3> + Clone) -> Option<Self> {
        let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
        let mut corners = Vec::with_capacity(HULL_DIRECTIONS);
        for step in 0..HULL_DIRECTIONS {
            let y = 1.0 - 2.0 * (step as f32 + 0.5) / HULL_DIRECTIONS as f32;
            let (sin, cos) = (golden * step as f32).sin_cos();
            let flat = (1.0 - y * y).sqrt();
            let direction = vec3(cos * flat, y, sin * flat);
            let far = points
                .clone()
                .max_by(|a, b| a.dot(direction).total_cmp(&b.dot(direction)))?;
            if !corners.contains(&far) {
                corners.push(far);
            }
        }
        let center = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let reach = corners
            .iter()
            .map(|corner| corner.distance(center))
            .fold(0.0, f32::max);
        let local: Vec<_> = corners.iter().map(|corner| vector(*corner - center)).collect();
        Some(Self {
            shape: SharedShape::convex_hull(&local)?,
            center,
            reach,
        })
    }
}

impl RigidBodies {
    pub fn new(walker_radius: f32, walker_height: f32) -> Self {
        let mut world = PhysicsWorld {
            gravity: vector(vec3(0.0, -GRAVITY, 0.0)),
            ..PhysicsWorld::default()
        };
        world.integration_parameters.dt = STEP;
        let half = walker_height * 0.5 - walker_radius;
        let walker = world
            .bodies
            .insert(RigidBodyBuilder::kinematic_position_based().translation(vector(Vec3::Y * -500.0)));
        let capsule = ColliderBuilder::new(SharedShape::capsule_y(half, walker_radius))
            .friction(0.2)
            .collision_groups(groups(WALKER, REST));
        world
            .colliders
            .insert_with_parent(capsule, walker, &mut world.bodies);
        Self {
            world,
            bodies: Vec::new(),
            walker,
            walker_lift: walker_height * 0.5,
            walker_from: Vec3::Y * -500.0,
            pending: 0.0,
            surroundings: Surroundings::default(),
            pushers: Vec::new(),
            walker_size: (half, walker_radius),
            changed: true,
            stale: false,
            shifted: false,
            pull: Vec3::Y * -GRAVITY,
            floor: None,
            breakables: Vec::new(),
            vehicles: Vec::new(),
            softs: Vec::new(),
            ropes: Vec::new(),
            crossings: rope::Crossings::default(),
            waters: water::Waters::default(),
            joints: joints::Joints::default(),
            zones: zones::Zones::default(),
            crew: cores::Crew::default(),
        }
    }

    pub fn set_pull(&mut self, pull: Vec3) {
        if self.pull.distance_squared(pull) < 1e-8 {
            return;
        }
        self.pull = pull;
        self.world.gravity = vector(pull);
        for body in &self.bodies {
            if let Some(state) = self.world.bodies.get_mut(body.handle) {
                state.wake_up(true);
            }
        }
        self.wake_softs();
        self.wake_ropes();
        self.wake_waters();
        self.changed = true;
    }

    pub fn add_terrain(&mut self, terrain: &Terrain<'_>) {
        let rows = terrain.heights.len() / terrain.columns;
        let turned = (0..terrain.columns)
            .flat_map(|column| (0..rows).map(move |row| terrain.heights[row * terrain.columns + column]))
            .collect();
        let size = vec3(
            (terrain.columns - 1) as f32 * terrain.spacing,
            1.0,
            (rows - 1) as f32 * terrain.spacing,
        );
        let middle = terrain.origin + vec3(size.x * 0.5, 0.0, size.z * 0.5);
        let field = ColliderBuilder::heightfield(Array2::new(rows, terrain.columns, turned), vector(size))
            .translation(vector(middle))
            .friction(0.9);
        self.world.colliders.insert(field);
        self.changed = true;
    }

    pub fn add_wall(&mut self, center: Vec3, half: Vec3, yaw: f32) {
        let block = ColliderBuilder::new(SharedShape::cuboid(half.x, half.y, half.z))
            .position(pose(Quat::from_rotation_y(yaw), center))
            .friction(0.7);
        self.world.colliders.insert(block);
        self.changed = true;
    }

    pub fn add(&mut self, shape: &Shape, desc: BodyDesc) -> usize {
        let place = (desc.rotation, desc.position + desc.rotation * shape.center);
        let body = RigidBodyBuilder::dynamic()
            .pose(pose(place.0, place.1))
            .linear_damping(desc.drag * 0.4)
            .angular_damping(desc.drag)
            .ccd_enabled(true)
            .sleeping(true);
        let handle = self.world.bodies.insert(body);
        let collider = ColliderBuilder::new(shape.shape.clone())
            .mass(desc.mass)
            .friction(desc.friction)
            .restitution(desc.bounce);
        self.world
            .colliders
            .insert_with_parent(collider, handle, &mut self.world.bodies);
        if let Some(body) = self.world.bodies.get_mut(handle) {
            body.sleep();
        }
        self.bodies.push(Body {
            handle,
            before: place,
            now: place,
            center: shape.center,
            reach: shape.reach,
            buoyancy: desc.buoyancy,
            moving: false,
            shape: shape.shape.clone(),
            held: None,
            calm: quiet::Calm::at(place),
            limp: false,
            asleep: false,
            swift: false,
        });
        self.changed = true;
        self.bodies.len() - 1
    }

    pub fn rest(&mut self) {
        cores::step(&mut self.world, &self.crew);
        for body in &self.bodies {
            if let Some(state) = self.world.bodies.get_mut(body.handle) {
                state.set_linvel(Vector::ZERO, false);
                state.set_angvel(Vector::ZERO, false);
                state.sleep();
            }
        }
    }

    pub fn advance(&mut self, delta: f32, feet: Option<Vec3>, mut moved: impl FnMut(usize, Affine3A)) {
        self.zones.begin();
        self.pending += delta.clamp(0.0, LONGEST_FRAME);
        let steps = (self.pending / STEP) as u32;
        let goal = feet.unwrap_or(Vec3::Y * -500.0) + Vec3::Y * self.walker_lift;
        if goal.distance(self.walker_from) > 1.5
            && let Some(walker) = self.world.bodies.get_mut(self.walker)
        {
            walker.set_position(pose(Quat::IDENTITY, goal), false);
            self.walker_from = goal;
            self.changed = true;
        }
        if self.is_quiet(goal) {
            let walked = self.walker_from != goal;
            self.skip(steps, goal);
            if steps > 0 && (walked || self.zones.moved) {
                self.watch_zones();
            }
        } else {
            self.simulate(steps, goal);
        }
        self.report(&mut moved);
    }

    fn simulate(&mut self, steps: u32, goal: Vec3) {
        if steps > 0 {
            self.catch_up();
            self.begin_waters();
        }
        let from = self.walker_from;
        for step in 1..=steps {
            self.pending -= STEP;
            let next = from.lerp(goal, step as f32 / steps as f32);
            if let Some(walker) = self.world.bodies.get_mut(self.walker) {
                walker.set_next_kinematic_translation(vector(next));
            }
            self.walker_from = next;
            self.move_pushers(step as f32 / steps as f32);
            self.pull(step, steps);
            self.float();
            self.roll_vehicles();
            self.step_softs();
            self.step_ropes();
            self.step_waters();
            self.run_joints();
            cores::step(&mut self.world, &self.crew);
            self.strain_joints();
            self.feel_hits();
            self.sleep_on();
            for body in &mut self.bodies {
                let Some(state) = self.world.bodies.get_mut(body.handle) else {
                    continue;
                };
                body.before = body.now;
                if !state.is_sleeping() && state.is_enabled() && !state.is_fixed() {
                    body.now = quiet::place(state);
                    body.moving = true;
                    body.calm.follow(body.now, body.reach, state);
                }
            }
            self.stop_lost();
            self.watch_zones();
        }
    }

    fn report(&mut self, moved: &mut impl FnMut(usize, Affine3A)) {
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        for (index, body) in self.bodies.iter_mut().enumerate() {
            if !body.moving {
                continue;
            }
            body.moving = body.before != body.now || body.held.is_some();
            let (rotation, middle) = match &body.held {
                Some(held) => held.shown(body.now),
                None => (
                    body.before.0.slerp(body.now.0, blend).normalize(),
                    body.before.1.lerp(body.now.1, blend),
                ),
            };
            let corner = middle - rotation * body.center;
            moved(index, Affine3A::from_rotation_translation(rotation, corner));
        }
    }

    fn float(&mut self) {
        for body in &self.bodies {
            let Some(state) = self.world.bodies.get_mut(body.handle) else {
                continue;
            };
            if state.is_sleeping() || state.is_fixed() || body.held.is_some() {
                continue;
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
            let Some(water) = self.surroundings.water else {
                continue;
            };
            let deep = ((body.reach + water - state.translation().y) / (2.0 * body.reach)).clamp(0.0, 1.0);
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

fn groups(member: Group, touches: Group) -> InteractionGroups {
    InteractionGroups::new(member, touches, InteractionTestMode::And)
}

fn vector(value: Vec3) -> Vector {
    Vector::from_array(value.to_array())
}

fn pose(rotation: Quat, position: Vec3) -> Pose {
    Pose::from_parts(vector(position), Rotation::from_array(rotation.to_array()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_terrain(&Terrain {
            heights: &[1.0; 42 * 32],
            columns: 42,
            origin: vec3(-20.5, 0.0, -15.5),
            spacing: 1.0,
        });
        bodies
    }

    fn ball(position: Vec3) -> BodyDesc {
        BodyDesc {
            rotation: Quat::IDENTITY,
            position,
            mass: 0.43,
            friction: 0.7,
            bounce: 0.5,
            drag: 0.5,
            buoyancy: 5.0,
        }
    }

    fn follow(bodies: &mut RigidBodies, frames: usize, mut feet: impl FnMut(f32) -> Option<Vec3>) -> Vec3 {
        let mut place = Vec3::ZERO;
        for frame in 0..frames {
            let time = frame as f32 / 60.0;
            bodies.advance(1.0 / 60.0, feet(time), |_, transform| {
                place = transform.translation.into()
            });
        }
        place
    }

    #[test]
    fn a_walker_kicks_a_ball_ahead() {
        let mut bodies = flat();
        let shape = Shape::ball(Vec3::Y * 0.11, 0.11);
        bodies.add(&shape, ball(vec3(1.0, 1.0, 0.0)));
        let place = follow(&mut bodies, 90, |time| {
            Some(vec3(time.min(1.0) * 2.8 - 1.0, 1.0, 0.0))
        });
        assert!(place.x > 2.2, "{place}");
        assert!((place.y - 1.0).abs() < 0.2, "{place}");
    }

    #[test]
    fn untouched_bodies_sleep_and_report_nothing() {
        let mut bodies = flat();
        let shape = Shape::ball(Vec3::Y * 0.11, 0.11);
        bodies.add(&shape, ball(vec3(5.0, 1.0, 5.0)));
        bodies.rest();
        let place = follow(&mut bodies, 60, |_| Some(vec3(-5.0, 1.0, 0.0)));
        assert_eq!(place, Vec3::ZERO);
    }

    #[test]
    fn walls_stop_a_pushed_box() {
        let mut bodies = flat();
        bodies.add_wall(vec3(3.0, 1.5, 0.0), vec3(0.2, 1.0, 5.0), 0.0);
        let corners = (0..8).map(|index| {
            let side = |bit: usize| if index >> bit & 1 == 0 { -0.2 } else { 0.2 };
            vec3(side(0), side(1) + 0.2, side(2))
        });
        let shape = Shape::hull(corners).expect("a box has a hull");
        bodies.add(&shape, ball(vec3(1.0, 1.0, 0.0)));
        let place = follow(&mut bodies, 150, |time| {
            Some(vec3((time * 2.0 - 1.0).min(2.0), 1.0, 0.0))
        });
        assert!(place.x < 2.75 && place.x > 1.5, "{place}");
    }

    #[test]
    fn a_ball_floats_on_water() {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        let shape = Shape::ball(Vec3::ZERO, 0.11);
        bodies.add(&shape, ball(vec3(0.0, 0.3, 0.0)));
        let place = follow(&mut bodies, 600, |time| {
            Some(vec3(time.min(0.2) - 0.45, -0.5, 0.0))
        });
        assert!(place.y.abs() < 0.12, "{place}");
    }
}
