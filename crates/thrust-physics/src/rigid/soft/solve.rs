use super::SoftDesc;
use super::lattice::{Bound, Cell, Lattice};
use thrust_core::math::{Affine3A, Mat3, Quat, Vec3};

pub const SUBSTEPS: usize = 4;
const LEAST_VOLUME: f32 = 0.05;
const FASTEST: f32 = 60.0;

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Node {
    pub place: Vec3,
    pub before: Vec3,
    pub velocity: Vec3,
    pub lightness: f32,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Anchor {
    pub node: usize,
    pub body: Option<usize>,
    pub local: Vec3,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Gel {
    pub size: Vec3,
    pub nodes: Vec<Node>,
    pub cells: Vec<Cell>,
    pub desc: SoftDesc,
}

fn turned(shape: &Mat3, from: Quat) -> Quat {
    let axes = Mat3::from_quat(from);
    let way =
        axes.x_axis.cross(shape.x_axis) + axes.y_axis.cross(shape.y_axis) + axes.z_axis.cross(shape.z_axis);
    let along = axes.x_axis.dot(shape.x_axis) + axes.y_axis.dot(shape.y_axis) + axes.z_axis.dot(shape.z_axis);
    let spin = way / (along.abs() + 1e-6);
    (Quat::from_scaled_axis(spin.clamp_length_max(1.0)) * from).normalize()
}

impl Bound {
    pub fn place(&self, nodes: &[Node]) -> Vec3 {
        let parts = self.nodes.iter().zip(self.shares);
        parts
            .map(|(node, share)| nodes[*node as usize].place * share)
            .sum()
    }

    pub fn turned(&self, nodes: &[Node], size: Vec3, normal: Vec3) -> Vec3 {
        let edge = |axis: usize| {
            let bit = 1 << axis;
            let ends = (0..8).filter(|index| index & bit == 0).map(|index| {
                let [low, high] = [index, index | bit].map(|end| nodes[self.nodes[end] as usize].place);
                (high - low) * (self.shares[index] + self.shares[index | bit])
            });
            ends.sum::<Vec3>() / size[axis]
        };
        let [x, y, z] = [edge(0), edge(1), edge(2)];
        (y.cross(z) * normal.x + z.cross(x) * normal.y + x.cross(y) * normal.z).normalize_or(Vec3::Y)
    }

    pub fn before(&self, nodes: &[Node]) -> Vec3 {
        let parts = self.nodes.iter().zip(self.shares);
        parts
            .map(|(node, share)| nodes[*node as usize].before * share)
            .sum()
    }

    pub fn lightness(&self, nodes: &[Node]) -> f32 {
        let parts = self.nodes.iter().zip(self.shares);
        parts
            .map(|(node, share)| nodes[*node as usize].lightness * share * share)
            .sum()
    }

    pub fn push(&self, nodes: &mut [Node], impulse: Vec3) {
        for (node, share) in self.nodes.iter().zip(self.shares) {
            let node = &mut nodes[*node as usize];
            node.place += impulse * (node.lightness * share);
        }
    }
}

impl Gel {
    pub fn new(lattice: &mut Lattice, desc: &SoftDesc) -> Self {
        let lightness = lattice.nodes.len() as f32 / desc.mass.max(1e-3);
        let nodes = lattice.nodes.iter().map(|place| {
            let place = desc.position + desc.rotation * *place;
            Node {
                place,
                before: place,
                velocity: Vec3::ZERO,
                lightness,
            }
        });
        let mut cells = std::mem::take(&mut lattice.cells);
        cells.iter_mut().for_each(|cell| cell.turn = desc.rotation);
        Self {
            size: lattice.size,
            nodes: nodes.collect(),
            cells,
            desc: *desc,
        }
    }

    pub fn fall(&mut self, pull: Vec3, delta: f32) {
        for node in &mut self.nodes {
            node.before = node.place;
            if node.lightness > 0.0 {
                node.velocity = (node.velocity + pull * delta).clamp_length_max(FASTEST);
                node.place += node.velocity * delta;
            }
        }
    }

    pub fn follow(&mut self, anchors: &[Anchor], share: f32, body: impl Fn(usize) -> [Affine3A; 2]) {
        for anchor in anchors {
            if let Some(index) = anchor.body {
                let [from, to] = body(index).map(|place| place.transform_point3(anchor.local));
                self.nodes[anchor.node].place = from.lerp(to, share);
            }
        }
    }

    pub fn hold_shape(&mut self, delta: f32) {
        let side = self.size.element_product().cbrt();
        let firm = self.desc.stiffness * side * 0.25 * delta * delta;
        let (half, whole) = (self.size * 0.5, self.size.element_product());
        let full = self.desc.fullness.clamp(0.0, 0.5) * 2.0;
        for cell in &mut self.cells {
            let nodes = cell.nodes.map(|node| self.nodes[node as usize]);
            let edge = |axis: usize| {
                let ends = (0..8).map(|index| {
                    let place = nodes[index].place;
                    if index >> axis & 1 == 1 { place } else { -place }
                });
                ends.sum::<Vec3>() * 0.25
            };
            let edges = Mat3::from_cols(edge(0), edge(1), edge(2));
            let shape = Mat3::from_cols(
                edges.x_axis / self.size.x,
                edges.y_axis / self.size.y,
                edges.z_axis / self.size.z,
            );
            cell.turn = turned(&(shape * cell.set.transpose()), cell.turn);
            let turn = Mat3::from_quat(cell.turn);
            if self.desc.yields > 0.0 {
                flow(cell, &(turn.transpose() * shape), &self.desc);
            }
            let middle = nodes.iter().map(|node| node.place).sum::<Vec3>() / 8.0;
            let goals = turn * cell.set * Mat3::from_diagonal(half);
            let sides = [
                edges.y_axis.cross(edges.z_axis),
                edges.z_axis.cross(edges.x_axis),
                edges.x_axis.cross(edges.y_axis),
            ];
            let volume = edges.x_axis.dot(sides[0]);
            let slopes: [Vec3; 8] = std::array::from_fn(|index| {
                let side = |axis: usize| {
                    if index >> axis & 1 == 1 {
                        sides[axis]
                    } else {
                        -sides[axis]
                    }
                };
                (side(0) + side(1) + side(2)) * 0.25
            });
            let steep: f32 = (0..8)
                .map(|index| slopes[index].length_squared() * nodes[index].lightness)
                .sum();
            let missing = whole - volume.max(whole * LEAST_VOLUME);
            let swell = if steep > 0.0 { missing * full / steep } else { 0.0 };
            for (index, node) in cell.nodes.iter().enumerate() {
                let sign = |axis: usize| if index >> axis & 1 == 1 { 1.0 } else { -1.0 };
                let goal = middle + goals * Vec3::new(sign(0), sign(1), sign(2));
                let node = &mut self.nodes[*node as usize];
                let give = firm * node.lightness;
                node.place += (goal - nodes[index].place) * (give / (1.0 + give));
                node.place += slopes[index] * (swell * node.lightness);
            }
        }
    }

    pub fn settle(&mut self, delta: f32) {
        for node in &mut self.nodes {
            node.velocity = (node.place - node.before) / delta;
        }
    }

    pub fn calm(&mut self, delta: f32) {
        let share = 1.0 / self.nodes.len() as f32;
        let middle = self.nodes.iter().map(|node| node.place).sum::<Vec3>() * share;
        let drift = self.nodes.iter().map(|node| node.velocity).sum::<Vec3>() * share;
        let (mut spin, mut inertia) = (Vec3::ZERO, Mat3::ZERO);
        for node in &self.nodes {
            let arm = node.place - middle;
            spin += arm.cross(node.velocity - drift);
            let square = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
            inertia += Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - square;
        }
        let turn = (inertia + Mat3::from_diagonal(Vec3::splat(1e-6))).inverse() * spin;
        let kept = (-self.desc.damping * delta).exp();
        for node in &mut self.nodes {
            let whole = drift + turn.cross(node.place - middle);
            node.velocity = whole + (node.velocity - whole) * kept;
        }
    }

    pub fn volume(&self) -> f32 {
        let volume = |cell: &Cell| {
            let edge = |axis: usize| {
                let ends = cell.nodes.iter().enumerate().map(|(index, node)| {
                    let place = self.nodes[*node as usize].place;
                    if index >> axis & 1 == 1 { place } else { -place }
                });
                ends.sum::<Vec3>() * 0.25
            };
            edge(0).dot(edge(1).cross(edge(2)))
        };
        let whole = self.size.element_product() * self.cells.len() as f32;
        self.cells.iter().map(volume).sum::<f32>() / whole
    }
}

fn length(matrix: &Mat3) -> f32 {
    let square = |axis: Vec3| axis.length_squared();
    (square(matrix.x_axis) + square(matrix.y_axis) + square(matrix.z_axis)).sqrt()
}

fn flow(cell: &mut Cell, shape: &Mat3, desc: &SoftDesc) {
    let strain = *shape - cell.set;
    let much = length(&strain);
    if much <= desc.yields {
        return;
    }
    let mut set = cell.set + strain * (1.0 - desc.yields / much);
    let bent = set - Mat3::IDENTITY;
    let far = length(&bent);
    if far > desc.deepest {
        set = Mat3::IDENTITY + bent * (desc.deepest / far);
    }
    let volume = set.determinant();
    if volume > LEAST_VOLUME {
        cell.set = set * (1.0 / volume.cbrt());
    }
}
