use super::lattice::Bound;
use super::solve::Node;
use crate::rigid::vector;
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
pub struct Touch {
    feeler: u16,
    partner: u16,
    place: Vec3,
    normal: Vec3,
    grip: f32,
    bounce: f32,
    push: f32,
}

#[derive(Default)]
pub struct Touches {
    pub partners: Vec<Partner>,
    pub list: Vec<Touch>,
}

impl Partner {
    fn of(handle: Option<RigidBodyHandle>, bodies: &RigidBodySet) -> Self {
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

    fn speed(&self, place: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(place - self.middle)
    }

    fn gone(&self, place: Vec3) -> Vec3 {
        self.moved[0] + self.moved[1].cross(place - self.middle)
    }

    fn give(&self, place: Vec3, way: Vec3) -> f32 {
        let arm = (place - self.middle).cross(way);
        self.lightness + arm.dot(self.turns * arm)
    }

    fn take(&mut self, place: Vec3, impulse: Vec3) {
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

fn nearest(collider: &Collider, from: Vec3) -> Option<(Vec3, Vec3)> {
    if collider.shape().as_heightfield().is_some() {
        let turn = Quat::from_array(collider.rotation().to_array());
        let up = turn * Vec3::Y;
        let ray = Ray::new(vector(from + up * BEHIND), vector(-up));
        let hit =
            collider
                .shape()
                .cast_ray_and_get_normal(collider.position(), &ray, BEHIND + REACH, true)?;
        let normal = plain(hit.normal);
        let normal = if normal.dot(up) < 0.0 { -normal } else { normal };
        return Some((from + up * (BEHIND - hit.time_of_impact), normal));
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
    (away > 1e-6 && (found.is_inside || away < REACH)).then(|| (surface, out / away))
}

impl Touches {
    pub fn clear(&mut self) {
        self.partners.clear();
        self.list.clear();
    }

    pub fn find(
        &mut self,
        feelers: &[Bound],
        places: &[Vec3],
        [grip, bounce]: [f32; 2],
        collider: &Collider,
        bodies: &RigidBodySet,
    ) {
        let bounds = collider.compute_aabb();
        let (low, high) = (plain(bounds.mins) - REACH, plain(bounds.maxs) + REACH);
        let partner = self.partners.len() as u16;
        let before = self.list.len();
        for (feeler, place) in places.iter().enumerate().take(feelers.len()) {
            if place.cmplt(low).any() || place.cmpgt(high).any() {
                continue;
            }
            if let Some((surface, normal)) = nearest(collider, *place) {
                self.list.push(Touch {
                    feeler: feeler as u16,
                    partner,
                    place: surface + normal * SKIN,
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
            partner.moved[0] += partner.velocity * delta;
            partner.moved[1] += partner.spin * delta;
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
            let Some(state) = partner.handle.and_then(|handle| bodies.get_mut(handle)) else {
                continue;
            };
            if let Some(mass) = partner.asleep {
                let list = self.list.iter().filter(|touch| touch.partner as usize == index);
                let push: f32 = list.map(|touch| touch.push).sum();
                if push / mass / delta > WAKES {
                    state.wake_up(true);
                    *pushed = true;
                }
            } else if partner.lightness > 0.0 {
                let [velocity, spin] = partner.first;
                state.set_linvel(state.linvel() + vector(partner.velocity - velocity), false);
                state.set_angvel(state.angvel() + vector(partner.spin - spin), false);
            }
        }
    }

    pub fn disturbed(&self) -> bool {
        self.partners
            .iter()
            .any(|partner| partner.velocity.length_squared() + partner.spin.length_squared() > 0.01)
    }
}
