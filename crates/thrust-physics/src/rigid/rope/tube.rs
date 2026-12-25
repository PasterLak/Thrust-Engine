use super::RopeDesc;
use crate::RigidBodies;
use std::f32::consts::TAU;
use thrust_core::math::Vec3;

impl RopeDesc {
    pub fn tube_triangles(&self, sides: usize) -> Vec<[u32; 3]> {
        let (pieces, sides) = (self.pieces.clamp(1, super::MOST_PIECES) as u32, sides as u32);
        let squares = (0..pieces).flat_map(|piece| (0..sides).map(move |side| (piece * 2 * sides, side)));
        let pairs = squares.flat_map(|(first, side)| {
            let next = (side + 1) % sides;
            let [a, b, c, d] = [side, next, side + sides, next + sides].map(|corner| first + corner);
            [[a, b, c], [b, d, c]]
        });
        pairs.collect()
    }
}

impl RigidBodies {
    pub fn rope_tube(&self, rope: usize, sides: usize, points: &mut Vec<Vec3>, normals: &mut Vec<Vec3>) {
        points.clear();
        normals.clear();
        let radius = self.ropes[rope].desc.radius;
        let joined = self.ropes[rope].chain.joined();
        let places = self.rope_points(rope);
        let mut steps = places.clone().zip(places.clone().skip(1)).zip(joined);
        let mut before = Vec3::ZERO;
        let mut across = Vec3::X;
        let mut last = None;
        for (index, place) in places.enumerate() {
            let step = steps.next();
            let ahead = step.filter(|(_, joined)| **joined);
            let ahead = ahead.map_or(Vec3::ZERO, |((from, to), _)| (to - from).normalize_or_zero());
            let along = (before + ahead).normalize_or(Vec3::Y);
            across = (across - along * across.dot(along)).normalize_or(along.any_orthonormal_vector());
            let ring = (place, across, along.cross(across));
            if let Some(start) = last.replace(ring) {
                let whole = joined[index - 1];
                let ends = [start, if whole { ring } else { start }];
                for (middle, side, up) in ends {
                    for corner in 0..sides {
                        let (sin, cos) = (corner as f32 / sides as f32 * TAU).sin_cos();
                        let out = side * cos + up * sin;
                        points.push(middle + out * if whole { radius } else { 0.0 });
                        normals.push(out);
                    }
                }
            }
            before = ahead;
        }
    }
}
