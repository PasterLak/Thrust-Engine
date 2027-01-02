use std::collections::HashMap;
use thrust_core::math::Vec3;

pub struct Triangle {
    pub corners: [Vec3; 3],
    face: Vec3,
    edges: [Vec3; 3],
    points: [Vec3; 3],
}

pub fn closest([a, b, c]: [Vec3; 3], place: Vec3) -> (Vec3, usize) {
    let (ab, ac, ap) = (b - a, c - a, place - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, 1);
    }
    let bp = place - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, 2);
    }
    let cp = place - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, 3);
    }
    let over_c = d1 * d4 - d3 * d2;
    if over_c <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (a + ab * (d1 / (d1 - d3)), 4);
    }
    let over_b = d5 * d2 - d1 * d6;
    if over_b <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (a + ac * (d2 / (d2 - d6)), 6);
    }
    let over_a = d3 * d6 - d5 * d4;
    if over_a <= 0.0 && d4 >= d3 && d5 >= d6 {
        return (b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))), 5);
    }
    let whole = (over_a + over_b + over_c).recip();
    (a + ab * (over_b * whole) + ac * (over_c * whole), 0)
}

impl Triangle {
    pub fn shift(&mut self, way: Vec3) {
        self.corners = self.corners.map(|corner| corner + way);
    }

    pub fn distance(&self, place: Vec3) -> (f32, f32) {
        let (near, part) = closest(self.corners, place);
        let away = place - near;
        let normal = match part {
            0 => self.face,
            1..4 => self.points[part - 1],
            _ => self.edges[part - 4],
        };
        (away.length_squared(), away.dot(normal))
    }
}

pub fn read(points: &[Vec3], triangles: &[[u32; 3]]) -> Vec<Triangle> {
    let mut same = HashMap::new();
    let mut welded = Vec::with_capacity(points.len());
    for point in points {
        let next = same.len() as u32;
        let bits = (*point + Vec3::ZERO).to_array().map(f32::to_bits);
        welded.push(*same.entry(bits).or_insert(next));
    }
    let mut around = vec![Vec3::ZERO; same.len()];
    let mut edges: HashMap<[u32; 2], Vec3> = HashMap::new();
    let edge = |a: u32, b: u32| [a.min(b), a.max(b)];
    let mut found = Vec::with_capacity(triangles.len());
    for corners in triangles {
        let [a, b, c] = corners.map(|corner| points[corner as usize]);
        let face = (b - a).cross(c - a).normalize_or_zero();
        if face == Vec3::ZERO {
            continue;
        }
        let names = corners.map(|corner| welded[corner as usize]);
        for (index, (at, [one, two])) in [(a, [b, c]), (b, [c, a]), (c, [a, b])].into_iter().enumerate() {
            around[names[index] as usize] += face * (one - at).angle_between(two - at);
            *edges
                .entry(edge(names[index], names[(index + 1) % 3]))
                .or_default() += face;
        }
        found.push(([a, b, c], face, names));
    }
    let finished = found.into_iter().map(|(corners, face, names)| Triangle {
        corners,
        face,
        edges: [0, 1, 2].map(|index| edges[&edge(names[index], names[(index + 1) % 3])]),
        points: names.map(|name| around[name as usize]),
    });
    finished.collect()
}
