use crate::{Mesh, Vertex};
use thrust_core::math::{Vec3, Vec4};

pub type Paint = fn(&Vertex) -> Vec4;

const MOST_TRIANGLES: usize = 20_000;
const REACH: f32 = 0.75;
const STAY: f32 = 0.05;

struct Spot {
    center: Vec3,
    area: f32,
    color: Vec4,
}

pub(crate) fn keep_colors(mesh: &Mesh, reduced: Vec<u32>, paint: Paint) -> Vec<u32> {
    if mesh.triangle_count() > MOST_TRIANGLES || reduced.is_empty() {
        return reduced;
    }
    let spots: Vec<_> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|corners| spot(mesh, *corners, paint))
        .collect();
    let mut chosen: Vec<_> = reduced.iter().map(|vertex| (*vertex, *vertex)).collect();
    chosen.sort_unstable();
    chosen.dedup();
    let reach = typical_edge(mesh, &reduced) * REACH;
    for (from, to) in &mut chosen {
        *to = nearest(mesh, &spots, *from, reach, paint);
    }
    let swap = |vertex: u32| {
        let found = chosen.binary_search_by_key(&vertex, |(from, _)| *from);
        found.map_or(vertex, |index| chosen[index].1)
    };
    let triangles = reduced.as_chunks::<3>().0.iter();
    triangles
        .map(|corners| corners.map(swap))
        .filter(|[a, b, c]| a != b && b != c && a != c)
        .flatten()
        .collect()
}

fn place(mesh: &Mesh, vertex: u32) -> Vec3 {
    Vec3::from_array(mesh.vertices[vertex as usize].position)
}

fn spot(mesh: &Mesh, corners: [u32; 3], paint: Paint) -> Spot {
    let [a, b, c] = corners.map(|vertex| place(mesh, vertex));
    let [first, second, third] = corners.map(|vertex| paint(&mesh.vertices[vertex as usize]));
    Spot {
        center: (a + b + c) / 3.0,
        area: (b - a).cross(c - a).length(),
        color: (first + second + third) / 3.0,
    }
}

fn typical_edge(mesh: &Mesh, indices: &[u32]) -> f32 {
    let triangles = indices.as_chunks::<3>().0;
    let edge = |[a, b, _]: &[u32; 3]| place(mesh, *a).distance(place(mesh, *b));
    triangles.iter().map(edge).sum::<f32>() / triangles.len().max(1) as f32
}

fn nearest(mesh: &Mesh, spots: &[Spot], vertex: u32, reach: f32, paint: Paint) -> u32 {
    let center = place(mesh, vertex);
    let near = |point: Vec3| point.distance_squared(center) / (reach * reach).max(f32::MIN_POSITIVE);
    let mut color = Vec4::ZERO;
    let mut area = 0.0;
    for spot in spots.iter().filter(|spot| near(spot.center) < 1.0) {
        color += spot.color * spot.area;
        area += spot.area;
    }
    if area <= 0.0 {
        return vertex;
    }
    let wanted = color / area;
    let cost = |candidate: u32| {
        let found = &mesh.vertices[candidate as usize];
        paint(found).distance_squared(wanted) + near(Vec3::from_array(found.position)) * STAY
    };
    (0..mesh.vertices.len() as u32)
        .filter(|candidate| near(place(mesh, *candidate)) < 1.0)
        .map(|candidate| (cost(candidate), candidate))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(vertex, |(_, candidate)| candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_takes_the_color_that_covers_its_surroundings() {
        let mut mesh = Mesh::default();
        let mut add = |x: f32, size: f32, color: f32| {
            let first = mesh.vertices.len() as u32;
            for [across, along] in [[0.0, 0.0], [size, 0.0], [0.0, size]] {
                mesh.vertices.push(Vertex {
                    position: [x + across, 0.0, along],
                    normal: 0,
                    uv: [color, 0.0],
                });
            }
            mesh.indices.extend([first, first + 1, first + 2]);
        };
        add(0.0, 1.0, 1.0);
        add(0.0, 0.1, 2.0);
        add(9.0, 1.0, 1.0);
        let paint = |vertex: &Vertex| Vec4::X * vertex.uv[0];
        let reduced = keep_colors(&mesh, vec![3, 6, 8], paint);
        assert_eq!(reduced, [0, 6, 8]);
        assert_eq!(keep_colors(&mesh, vec![0, 6, 8], paint), [0, 6, 8]);
    }
}
