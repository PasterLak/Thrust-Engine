pub(super) mod lattice;
pub(super) mod solve;
pub(super) mod touch;
mod wet;

use super::{RigidBodies, STEP, vector};
use lattice::{Bound, Lattice};
use rapier3d::prelude::{Aabb, Collider, QueryFilter};
use solve::{Anchor, Gel, SUBSTEPS};
use thrust_core::math::{Affine3A, Quat, Vec3};
use touch::{Touches, plain};

const DROWSY: f32 = 0.05;
const PATIENCE: f32 = 0.5;
const STIRS: f32 = 0.1;
const MARGIN: f32 = 0.06;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct SoftDesc {
    pub rotation: Quat,
    pub position: Vec3,
    pub mass: f32,
    pub friction: f32,
    pub bounce: f32,
    pub cell: f32,
    pub stiffness: f32,
    pub fullness: f32,
    pub damping: f32,
    pub yields: f32,
    pub deepest: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Soft {
    gel: Gel,
    skin: Vec<Bound>,
    faces: Vec<[u32; 3]>,
    feelers: Vec<Bound>,
    places: Vec<Vec3>,
    speeds: Vec<Vec3>,
    shown: [Vec<Vec3>; 2],
    anchors: Vec<Anchor>,
    touches: Touches,
    middle: Vec3,
    reach: f32,
    still: f32,
    moving: bool,
}

impl Default for SoftDesc {
    fn default() -> Self {
        Self {
            rotation: Quat::IDENTITY,
            position: Vec3::ZERO,
            mass: 1.0,
            friction: 0.8,
            bounce: 0.0,
            cell: 0.15,
            stiffness: 2e4,
            fullness: 0.45,
            damping: 3.0,
            yields: 0.0,
            deepest: 0.6,
        }
    }
}

impl Soft {
    fn asleep(&self) -> bool {
        self.still >= PATIENCE
    }

    fn sense(&mut self) -> [Vec3; 2] {
        let nodes = &self.gel.nodes;
        self.places.clear();
        self.places
            .extend(self.feelers.iter().map(|feeler| feeler.place(nodes)));
        let edges = [Vec3::INFINITY, Vec3::NEG_INFINITY];
        let [low, high] = self
            .places
            .iter()
            .fold(edges, |[low, high], place| [low.min(*place), high.max(*place)]);
        self.middle = (low + high) * 0.5;
        self.reach = low.distance(high) * 0.5;
        [low - MARGIN, high + MARGIN]
    }

    fn step(&mut self, pull: Vec3, bodies: &[super::Body]) {
        let delta = STEP / SUBSTEPS as f32;
        let body = |index: usize| {
            [bodies[index].before, bodies[index].now]
                .map(|(turn, place)| Affine3A::from_rotation_translation(turn, place))
        };
        self.speeds.clear();
        let nodes = &self.gel.nodes;
        self.speeds.extend(self.feelers.iter().map(|feeler| {
            let parts = feeler.nodes.iter().zip(feeler.shares);
            parts
                .map(|(node, share)| nodes[*node as usize].velocity * share)
                .sum::<Vec3>()
        }));
        for step in 0..SUBSTEPS {
            self.touches.begin(delta);
            self.gel.fall(pull, delta);
            self.gel
                .follow(&self.anchors, (step + 1) as f32 / SUBSTEPS as f32, body);
            self.gel.hold_shape(delta);
            self.touches.keep_out(&self.feelers, &mut self.gel.nodes, delta);
            self.gel.settle(delta);
        }
        self.gel.calm(STEP);
        self.touches
            .bounce(&self.feelers, &mut self.gel.nodes, &self.speeds);
        let speeds = self.gel.nodes.iter().map(|node| node.velocity.length_squared());
        let fastest = speeds.fold(0.0, f32::max);
        if fastest > DROWSY * DROWSY || self.touches.disturbed() {
            self.still = 0.0;
        } else {
            self.still += STEP;
        }
    }

    fn show(&mut self) {
        self.moving = !self.asleep() || self.shown[0] != self.shown[1];
        self.shown.swap(0, 1);
        let nodes = &self.gel.nodes;
        self.shown[1].clear();
        self.shown[1].extend(self.skin.iter().map(|bound| bound.place(nodes)));
    }
}

impl RigidBodies {
    pub fn add_soft(&mut self, points: &[Vec3], triangles: &[[u32; 3]], desc: &SoftDesc) -> Option<usize> {
        let mut lattice = Lattice::new(points, triangles, desc.cell)?;
        let gel = Gel::new(&mut lattice, desc);
        let shown: Vec<Vec3> = lattice.skin.iter().map(|bound| bound.place(&gel.nodes)).collect();
        let feelers = lattice.feelers.len();
        let mut soft = Soft {
            gel,
            skin: lattice.skin,
            faces: triangles.to_vec(),
            feelers: lattice.feelers,
            places: Vec::with_capacity(feelers),
            speeds: Vec::with_capacity(feelers),
            shown: [shown.clone(), shown],
            anchors: Vec::new(),
            touches: Touches::default(),
            middle: Vec3::ZERO,
            reach: 0.0,
            still: 0.0,
            moving: true,
        };
        soft.sense();
        self.softs.push(soft);
        self.changed = true;
        Some(self.softs.len() - 1)
    }

    pub fn soft_points(&self, soft: usize) -> impl ExactSizeIterator<Item = Vec3> + '_ {
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        let [before, now] = &self.softs[soft].shown;
        before
            .iter()
            .zip(now)
            .map(move |(before, now)| before.lerp(*now, blend))
    }

    pub fn soft_normals<'a>(
        &'a self,
        soft: usize,
        normals: impl Iterator<Item = Vec3> + 'a,
    ) -> impl Iterator<Item = Vec3> + 'a {
        let Soft { gel, skin, .. } = &self.softs[soft];
        skin.iter()
            .zip(normals)
            .map(|(bound, normal)| bound.turned(&gel.nodes, gel.size, normal))
    }

    pub fn soft_moves(&self, soft: usize) -> bool {
        self.softs[soft].moving
    }

    pub fn soft_volume(&self, soft: usize) -> f32 {
        self.softs[soft].gel.volume()
    }

    pub fn hold_soft(&mut self, soft: usize, near: Vec3, reach: f32, body: Option<usize>) -> usize {
        let soft = &mut self.softs[soft];
        let place = body.map(|body| self.bodies[body].now);
        let mut held = 0;
        for (index, node) in soft.gel.nodes.iter_mut().enumerate() {
            if node.place.distance(near) > reach {
                continue;
            }
            held += 1;
            (node.lightness, node.velocity) = (0.0, Vec3::ZERO);
            soft.anchors.retain(|anchor| anchor.node != index);
            soft.anchors.push(Anchor {
                node: index,
                body,
                local: place.map_or(node.place, |(turn, middle)| {
                    turn.inverse() * (node.place - middle)
                }),
            });
        }
        soft.still = 0.0;
        self.changed = true;
        held
    }

    pub fn strike_soft(&mut self, soft: usize, point: Vec3, impulse: Vec3, reach: f32) {
        let soft = &mut self.softs[soft];
        let near = |place: Vec3| (1.0 - place.distance(point) / reach.max(1e-3)).max(0.0);
        let sum: f32 = soft.gel.nodes.iter().map(|node| near(node.place)).sum();
        for node in &mut soft.gel.nodes {
            node.velocity += impulse * (near(node.place) / sum.max(1e-3) * node.lightness);
        }
        soft.still = 0.0;
        self.changed = true;
    }

    pub(super) fn softs_rest(&self, passes: impl Fn(Vec3, f32) -> bool) -> bool {
        self.softs
            .iter()
            .all(|soft| soft.asleep() && !soft.moving && !passes(soft.middle, soft.reach))
    }

    pub(super) fn wake_softs(&mut self) {
        self.softs.iter_mut().for_each(|soft| soft.still = 0.0);
    }

    pub(super) fn step_softs(&mut self) {
        let mut softs = std::mem::take(&mut self.softs);
        for soft in &mut softs {
            let [low, high] = soft.sense();
            let world = &mut self.world;
            let seen = world.query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
            let around = || seen.intersect_aabb_conservative(Aabb::new(vector(low), vector(high)));
            if soft.asleep() {
                let stirs = |collider: &Collider| {
                    let body = collider.parent().and_then(|body| world.bodies.get(body));
                    body.is_some_and(|body| !body.is_sleeping() && plain(body.linvel()).length() > STIRS)
                };
                let carried = soft.anchors.iter().filter_map(|anchor| anchor.body);
                let carried = carried.map(|body| &self.bodies[body]);
                if !around().any(|(_, collider)| stirs(collider))
                    && !carried.into_iter().any(|body| body.before != body.now)
                {
                    if soft.moving {
                        soft.show();
                    }
                    continue;
                }
                soft.still = 0.0;
            }
            soft.touches.clear();
            let desc = &soft.gel.desc;
            for (_, collider) in around() {
                let own = collider.parent().is_some_and(|parent| {
                    let held = soft.anchors.iter().filter_map(|anchor| anchor.body);
                    held.into_iter().any(|body| self.bodies[body].handle == parent)
                });
                if !own {
                    let feel = [desc.friction, desc.bounce];
                    soft.touches.find(
                        &soft.feelers,
                        &soft.places,
                        feel,
                        (collider, &self.fields),
                        &world.bodies,
                    );
                }
            }
            soft.step(self.pull, &self.bodies);
            soft.touches
                .hand_over(&mut world.bodies, STEP / SUBSTEPS as f32, &mut self.changed);
            soft.show();
        }
        self.softs = softs;
    }

    pub(super) fn shift_softs(&mut self, way: Vec3) {
        for soft in &mut self.softs {
            for place in soft.shown.iter_mut().flatten() {
                *place -= way;
            }
            for node in &mut soft.gel.nodes {
                node.place -= way;
                node.before -= way;
            }
            soft.middle -= way;
        }
    }
}

#[cfg(test)]
mod tests;
