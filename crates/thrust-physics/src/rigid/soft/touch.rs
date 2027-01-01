use super::lattice::Bound;
use super::solve::Node;
use crate::rigid::solid::Fields;
use crate::rigid::vector;
use rapier3d::parry::query::PointQueryWithLocation;
use rapier3d::prelude::{Collider, Ray, RigidBody, RigidBodyHandle, RigidBodySet, Vector};
use thrust_core::math::{Mat3, Quat, Vec3};

const SKIN: f32 = 0.004;
const REACH: f32 = 0.06;
const BEHIND: f32 = 0.6;
const WAKES: f32 = 0.25;
const BOUNCES_FROM: f32 = 0.7;

pub fn plain(value: Vector) -> Vec3 {
    Vec3::from_array(value.to_array())
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Partner {
    handle: Option<RigidBodyHandle>,
    middle: Vec3,
    lightness: f32,
    turns: Mat3,
    velocity: Vec3,
    spin: Vec3,
    first: [Vec3; 2],
    moved: [Vec3; 2],
    asleep: Option<f32>,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Touch {
    feeler: u16,
    partner: u16,
    place: Vec3,
    normal: Vec3,
    grip: f32,
    bounce: f32,
    push: f32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Touches {
    pub partners: Vec<Partner>,
    pub list: Vec<Touch>,
    thick: f32,
}

impl Partner {
    pub fn of(handle: Option<RigidBodyHandle>, bodies: &RigidBodySet) -> Self {
        let state = handle.and_then(|handle| bodies.get(handle));
        let moves = state.filter(|state| state.is_dynamic() && !state.is_sleeping());
        let turns = moves.map_or(Mat3::ZERO, turning);
        let [velocity, spin] = state.map_or([Vec3::ZERO; 2], |state| {
            [plain(state.linvel()), plain(state.angvel())]
        });
        Self {
            handle,
            middle: state.map_or(Vec3::ZERO, |state| plain(state.center_of_mass())),
            lightness: moves.map_or(0.0, |state| 1.0 / state.mass().max(1e-3)),
            turns,
            velocity,
            spin,
            first: [velocity, spin],
            moved: [Vec3::ZERO; 2],
            asleep: state
                .filter(|state| state.is_dynamic() && state.is_sleeping())
                .map(|state| state.mass()),
        }
    }

    pub fn loose(mass: f32, [middle, velocity, spin]: [Vec3; 3], turns: Mat3) -> Self {
        Self {
            handle: None,
            middle,
            lightness: 1.0 / mass.max(1e-3),
            turns,
            velocity,
            spin,
            first: [velocity, spin],
            moved: [Vec3::ZERO; 2],
            asleep: None,
        }
    }

    pub fn gained(&self) -> [Vec3; 3] {
        let [velocity, spin] = self.first;
        [self.middle, self.velocity - velocity, self.spin - spin]
    }

    pub fn speed(&self, place: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(place - self.middle)
    }

    pub fn gone(&self, place: Vec3) -> Vec3 {
        self.moved[0] + self.moved[1].cross(place - self.middle)
    }

    pub fn give(&self, place: Vec3, way: Vec3) -> f32 {
        let arm = (place - self.middle).cross(way);
        self.lightness + arm.dot(self.turns * arm)
    }

    pub fn go(&mut self, delta: f32) {
        self.moved[0] += self.velocity * delta;
        self.moved[1] += self.spin * delta;
    }

    pub fn fall(&mut self, speed: Vec3) {
        self.velocity += speed;
    }

    pub fn stand(&self) -> [Vec3; 4] {
        [self.velocity, self.spin, self.moved[0], self.moved[1]]
    }

    pub fn echo(&mut self, [velocity, spin, way, turn]: [Vec3; 4]) {
        if self.moves() {
            self.velocity += velocity;
            self.spin += spin;
            self.first[0] += velocity;
            self.first[1] += spin;
            self.moved[0] += way;
            self.moved[1] += turn;
        }
    }

    pub fn handle(&self) -> Option<RigidBodyHandle> {
        self.handle
    }

    pub fn asleep(&self) -> Option<f32> {
        self.asleep
    }

    pub fn moves(&self) -> bool {
        self.lightness > 0.0
    }

    pub fn hand_over(&self, bodies: &mut RigidBodySet, stirs: bool, pushed: &mut bool) {
        let Some(state) = self.handle.and_then(|handle| bodies.get_mut(handle)) else {
            return;
        };
        if self.asleep.is_some() {
            if stirs {
                state.wake_up(true);
                *pushed = true;
            }
        } else if self.moves() {
            let [velocity, spin] = self.first;
            state.set_linvel(state.linvel() + vector(self.velocity - velocity), false);
            state.set_angvel(state.angvel() + vector(self.spin - spin), false);
        }
    }

    pub fn shove(&mut self, place: Vec3, impulse: Vec3, delta: f32) {
        let before = [self.velocity, self.spin];
        self.take(place, impulse);
        self.moved[0] += (self.velocity - before[0]) * delta;
        self.moved[1] += (self.spin - before[1]) * delta;
    }

    pub fn take(&mut self, place: Vec3, impulse: Vec3) {
        self.velocity += impulse * self.lightness;
        self.spin += self.turns * (place - self.middle).cross(impulse);
    }
}

fn turning(state: &RigidBody) -> Mat3 {
    let axis = |axis: Vec3| {
        let turned = state.mass_properties().effective_world_inv_inertia * vector(axis);
        plain(turned)
    };
    Mat3::from_cols(axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z))
}

pub fn nearest(collider: &Collider, fields: &Fields, from: Vec3, reach: f32) -> Option<(Vec3, Vec3)> {
    if let Some(field) = fields.of(collider) {
        let pose = collider.position();
        let place = plain(pose.inverse_transform_point(vector(from)));
        if let Some(near) = field.at(place) {
            let normal = plain(pose.transform_vector(vector(near.normal)));
            return (near.distance < reach).then_some((from - normal * near.distance, normal));
        }
        if !field.is_inside(place) {
            return None;
        }
    }
    if collider.shape().as_heightfield().is_some() {
        let turn = Quat::from_array(collider.rotation().to_array());
        let up = turn * Vec3::Y;
        let ray = Ray::new(vector(from + up * BEHIND), vector(-up));
        let hit =
            collider
                .shape()
                .cast_ray_and_get_normal(collider.position(), &ray, BEHIND + reach, true)?;
        let normal = plain(hit.normal);
        let normal = if normal.dot(up) < 0.0 { -normal } else { normal };
        return Some((from + up * (BEHIND - hit.time_of_impact), normal));
    }
    if let Some(mesh) = collider.shape().as_trimesh() {
        let pose = collider.position();
        let place = pose.inverse_transform_point(vector(from));
        let (found, (triangle, _)) =
            mesh.project_local_point_and_get_location_with_max_dist(place, false, reach.max(BEHIND))?;
        let surface = plain(pose.transform_point(found.point));
        let face = plain(pose.transform_vector(mesh.triangle(triangle).normal()?));
        let away = from - surface;
        let long = away.length();
        let is_above = away.dot(face) > long * 0.05;
        let normal = if is_above { away / long } else { face };
        return (long < if is_above { reach } else { BEHIND }).then_some((surface, normal));
    }
    let found = collider
        .shape()
        .project_point(collider.position(), vector(from), false);
    let surface = plain(found.point);
    let out = if found.is_inside {
        surface - from
    } else {
        from - surface
    };
    let away = out.length();
    (away > 1e-6 && (found.is_inside || away < reach)).then(|| (surface, out / away))
}

impl Touches {
    pub fn thick(thick: f32) -> Self {
        Self {
            thick,
            ..Self::default()
        }
    }

    pub fn clear(&mut self) {
        self.partners.clear();
        self.list.clear();
    }

    pub fn find(
        &mut self,
        feelers: &[Bound],
        places: &[Vec3],
        [grip, bounce]: [f32; 2],
        (collider, fields): (&Collider, &Fields),
        bodies: &RigidBodySet,
    ) {
        let reach = REACH + self.thick;
        let bounds = collider.compute_aabb();
        let (low, high) = (plain(bounds.mins) - reach, plain(bounds.maxs) + reach);
        let partner = self.partners.len() as u16;
        let before = self.list.len();
        for (feeler, place) in places.iter().enumerate().take(feelers.len()) {
            if place.cmplt(low).any() || place.cmpgt(high).any() {
                continue;
            }
            if let Some((surface, normal)) = nearest(collider, fields, *place, reach) {
                self.list.push(Touch {
                    feeler: feeler as u16,
                    partner,
                    place: surface + normal * (SKIN + self.thick),
                    normal,
                    grip: (grip * collider.friction()).sqrt(),
                    bounce: bounce.max(collider.restitution()),
                    push: 0.0,
                });
            }
        }
        if self.list.len() > before {
            self.partners.push(Partner::of(collider.parent(), bodies));
        }
    }

    pub fn begin(&mut self, delta: f32) {
        for partner in &mut self.partners {
            partner.go(delta);
        }
        self.list.iter_mut().for_each(|touch| touch.push = 0.0);
    }

    pub fn keep_out(&mut self, feelers: &[Bound], nodes: &mut [Node], delta: f32) {
        for touch in &mut self.list {
            let partner = &mut self.partners[touch.partner as usize];
            let feeler = &feelers[touch.feeler as usize];
            let place = feeler.place(nodes);
            let gone = partner.gone(place);
            let deep = (touch.place + gone - place).dot(touch.normal);
            if deep <= 0.0 {
                continue;
            }
            let light = feeler.lightness(nodes);
            let give = light + partner.give(place, touch.normal);
            if give <= 0.0 {
                continue;
            }
            let push = deep / give;
            touch.push += push;
            feeler.push(nodes, touch.normal * push);
            partner.take(place, touch.normal * (-push / delta));
            let slid = feeler.place(nodes) - feeler.before(nodes) - partner.speed(place) * delta;
            let slid = slid - touch.normal * slid.dot(touch.normal);
            let far = slid.length();
            if far > 1e-7 {
                let way = slid / far;
                let held = (far / (light + partner.give(place, way))).min(push * touch.grip);
                feeler.push(nodes, way * -held);
                partner.take(place, way * (held / delta));
            }
        }
    }

    pub fn bounce(&self, feelers: &[Bound], nodes: &mut [Node], fell: &[Vec3]) {
        for touch in self
            .list
            .iter()
            .filter(|touch| touch.push > 0.0 && touch.bounce > 0.0)
        {
            let feeler = &feelers[touch.feeler as usize];
            let into = -fell[touch.feeler as usize].dot(touch.normal);
            if into < BOUNCES_FROM {
                continue;
            }
            for (node, share) in feeler.nodes.iter().zip(feeler.shares) {
                let node = &mut nodes[*node as usize];
                let away = node.velocity.dot(touch.normal);
                let wanted = into * touch.bounce;
                if away < wanted && node.lightness > 0.0 {
                    node.velocity += touch.normal * ((wanted - away) * share);
                }
            }
        }
    }

    pub fn hand_over(&self, bodies: &mut RigidBodySet, delta: f32, pushed: &mut bool) {
        for (index, partner) in self.partners.iter().enumerate() {
            let stirs = partner.asleep.is_some_and(|mass| {
                let list = self.list.iter().filter(|touch| touch.partner as usize == index);
                let push: f32 = list.map(|touch| touch.push).sum();
                push / mass / delta > WAKES
            });
            partner.hand_over(bodies, stirs, pushed);
        }
    }

    pub fn disturbed(&self) -> bool {
        self.partners
            .iter()
            .any(|partner| partner.velocity.length_squared() + partner.spin.length_squared() > 0.01)
    }
}
