use crate::mesh::{Mesh, Vertex, encode_normal};
use crate::simplify::{clusters, simplify_thin};
use image::GrayImage;
use std::collections::HashMap;
use thrust_core::Random;
use thrust_core::math::{Quat, Vec3};

const LARGEST_NEEDLE: usize = 24;
const STEM_SHARE: f32 = 0.1;
const SLENDER: f32 = 0.03;
const THINNEST: f32 = 0.0013;
const PAIRED: f32 = 0.12;
const CELL: f32 = 0.04;
const PICKS: usize = 10;

struct Stems(HashMap<[i32; 3], Vec<Vec3>>);

impl Stems {
    fn cell(p: Vec3) -> [i32; 3] {
        (p / CELL).floor().as_ivec3().to_array()
    }

    fn collect(mesh: &Mesh, indices: &[u32]) -> Self {
        let mut cells: HashMap<_, Vec<Vec3>> = HashMap::new();
        for index in indices {
            let p = Vec3::from(mesh.vertices[*index as usize].position);
            cells.entry(Self::cell(p)).or_default().push(p);
        }
        Self(cells)
    }

    fn distance(&self, p: Vec3) -> f32 {
        let [x, y, z] = Self::cell(p);
        let mut nearest = f32::MAX;
        for offset in 0..27 {
            let cell = [x + offset % 3 - 1, y + offset / 3 % 3 - 1, z + offset / 9 - 1];
            for stem in self.0.get(&cell).into_iter().flatten() {
                nearest = nearest.min(stem.distance_squared(p));
            }
        }
        nearest
    }
}

pub(crate) fn draw_needles(mesh: &Mesh, alpha: Option<&GrayImage>, share: f32, growth: f32) -> Mesh {
    let owners = clusters(mesh);
    let mut sizes = vec![0usize; mesh.vertices.len()];
    let triangles = mesh.indices.as_chunks::<3>().0;
    let owner = |triangle: &[u32; 3]| owners[triangle[0] as usize];
    for triangle in triangles {
        sizes[owner(triangle) as usize] += 1;
    }
    let (mut cards, stems): (Vec<[u32; 3]>, Vec<[u32; 3]>) = triangles
        .iter()
        .partition(|triangle| sizes[owner(triangle) as usize] <= LARGEST_NEEDLE);
    cards.sort_by_key(|triangle| owner(triangle));
    let stems: Vec<u32> = stems.into_iter().flatten().collect();
    let near = Stems::collect(mesh, &stems);
    let mut result = simplify_thin(mesh, &stems, STEM_SHARE);
    let mut random = Random::new(11);
    for card in cards.chunk_by(|a, b| owner(a) == owner(b)) {
        if random.unit() < share {
            draw(mesh, card, &near, alpha, growth, &mut random, &mut result);
        }
    }
    result
}

fn colored(mesh: &Mesh, card: &[[u32; 3]], alpha: Option<&GrayImage>, random: &mut Random) -> [f32; 2] {
    let mut best = ([0.0; 2], -1.0);
    for _ in 0..PICKS {
        let corners = card[random.index(card.len())].map(|index| mesh.vertices[index as usize].uv);
        let (a, b) = (random.unit(), random.unit());
        let (a, b) = if a + b > 1.0 { (1.0 - a, 1.0 - b) } else { (a, b) };
        let uv = [0, 1].map(|axis| {
            let [o, x, y] = corners.map(|corner| corner[axis]);
            o + (x - o) * a + (y - o) * b
        });
        let opacity = alpha.map_or(1.0, |alpha| {
            let at = |value: f32, side: u32| ((value.rem_euclid(1.0) * side as f32) as u32).min(side - 1);
            let texel = alpha.get_pixel(at(uv[0], alpha.width()), at(uv[1], alpha.height()));
            f32::from(texel.0[0]) / 255.0
        });
        if opacity > best.1 {
            best = (uv, opacity);
        }
    }
    best.0
}

fn draw(
    mesh: &Mesh,
    card: &[[u32; 3]],
    stems: &Stems,
    alpha: Option<&GrayImage>,
    growth: f32,
    random: &mut Random,
    result: &mut Mesh,
) {
    let points = || {
        card.iter()
            .flatten()
            .map(|index| Vec3::from(mesh.vertices[*index as usize].position))
    };
    let farthest = |from: Vec3| {
        points()
            .max_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .unwrap_or(from)
    };
    let one = farthest(points().next().unwrap_or(Vec3::ZERO));
    let other = farthest(one);
    let (root, tip) = if stems.distance(one) <= stems.distance(other) {
        (one, other)
    } else {
        (other, one)
    };
    let along = (tip - root).normalize_or(Vec3::Y);
    let side = points()
        .map(|p| (p - root).reject_from_normalized(along))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap_or(Vec3::ZERO);
    let length = root.distance(tip);
    let up = (Vec3::Y - along * along.y).normalize_or(Vec3::X);
    let pair = side.length() > length * PAIRED;
    let tips = if pair {
        [tip - side * 0.45, tip + side * 0.45]
    } else {
        [tip; 2]
    };
    for tip in &tips[..if pair { 2 } else { 1 }] {
        let facing = Quat::from_axis_angle(along, random.range(-1.1, 1.1)) * up;
        let half = along.cross(facing) * ((length * SLENDER + THINNEST) * 0.5 * growth);
        let uv = colored(mesh, card, alpha, random);
        let normal = encode_normal(facing.to_array());
        let base = result.vertices.len() as u32;
        result
            .vertices
            .extend([root - half, root + half, *tip].map(|position| Vertex {
                position: position.to_array(),
                normal,
                uv,
            }));
        result.indices.extend([base, base + 1, base + 2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn cards() -> Mesh {
        let mut mesh = Mesh::default();
        for needle in 0..400 {
            let x = 1.0 + needle as f32;
            let corners = [
                [x, 0.0, 0.0],
                [x + 0.07, 0.0, 0.0],
                [x + 0.07, 0.004, 0.0],
                [x, 0.004, 0.0],
            ];
            let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            mesh.quad(corners, uvs, [0.0, 0.0, 1.0]);
        }
        mesh
    }

    #[test]
    fn a_needle_keeps_its_length_and_becomes_one_triangle() {
        let all = draw_needles(&cards(), None, 1.0, 1.0);
        assert_eq!(all.triangle_count(), 400);
        let [a, b, tip] = [0, 1, 2].map(|index| Vec3::from(all.vertices[index].position));
        assert!((0.065..0.075).contains(&((a + b) * 0.5).distance(tip)));
        assert!(a.distance(b) < 0.004);
        let half = draw_needles(&cards(), None, 0.5, 1.0).triangle_count();
        assert!((160..240).contains(&half));
    }

    #[test]
    fn needles_take_their_color_from_opaque_texels() {
        let alpha = GrayImage::from_fn(8, 8, |x, _| Luma([if x < 4 { 255 } else { 0 }]));
        let drawn = draw_needles(&cards(), Some(&alpha), 1.0, 1.0);
        let opaque = drawn.vertices.iter().filter(|vertex| vertex.uv[0] < 0.5).count();
        assert!(opaque * 100 > drawn.vertices.len() * 98);
    }
}
