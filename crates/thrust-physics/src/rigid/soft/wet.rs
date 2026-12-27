use super::touch::Partner;
use super::{MARGIN, Soft};
use crate::rigid::water::surface::{Faces, Surface};
use thrust_core::math::{Mat3, Vec3};

const SLIM: f32 = 1e-6;

impl Soft {
    pub fn surface(&self) -> Surface<'_> {
        let wide = self.reach + MARGIN;
        Surface {
            faces: Faces::List(&self.faces),
            places: &self.shown[1],
            edges: [self.middle - wide, self.middle + wide],
            fastest: 0.0,
        }
    }

    pub fn fastest(&self) -> f32 {
        if self.asleep() {
            return 0.0;
        }
        let speeds = self.gel.nodes.iter().map(|node| node.velocity.length_squared());
        speeds.fold(0.0, f32::max).sqrt()
    }

    pub fn partner(&self) -> Partner {
        let nodes = &self.gel.nodes;
        let share = 1.0 / nodes.len().max(1) as f32;
        let middle = nodes.iter().map(|node| node.place).sum::<Vec3>() * share;
        if self.asleep() || !self.anchors.is_empty() {
            return Partner::loose(f32::INFINITY, [middle, Vec3::ZERO, Vec3::ZERO], Mat3::ZERO);
        }
        let mass = self.gel.desc.mass.max(1e-3);
        let velocity = nodes.iter().map(|node| node.velocity).sum::<Vec3>() * share;
        let (mut turning, mut inertia) = (Vec3::ZERO, Mat3::ZERO);
        for node in nodes {
            let arm = node.place - middle;
            turning += arm.cross(node.velocity);
            let across = Mat3::from_cols(arm * arm.x, arm * arm.y, arm * arm.z);
            inertia += Mat3::from_diagonal(Vec3::splat(arm.length_squared())) - across;
        }
        let turns = (inertia + Mat3::from_diagonal(Vec3::splat(SLIM))).inverse();
        Partner::loose(
            mass,
            [middle, velocity, turns * turning],
            turns * (1.0 / (mass * share)),
        )
    }

    pub fn hand_over(&mut self, partner: &Partner, stirs: bool, changed: &mut bool) {
        if self.asleep() {
            if stirs {
                self.still = 0.0;
                *changed = true;
            }
            return;
        }
        let [middle, velocity, spin] = partner.gained();
        for node in &mut self.gel.nodes {
            if node.lightness > 0.0 {
                node.velocity += velocity + spin.cross(node.place - middle);
            }
        }
    }
}
