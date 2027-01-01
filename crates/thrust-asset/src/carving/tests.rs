use super::*;

fn ball(side: u32) -> Mesh {
    let mut mesh = Mesh::default();
    for face in 0..6 {
        let start = mesh.vertices.len() as u32;
        for y in 0..=side {
            for x in 0..=side {
                let [u, v] = [x, y].map(|at| (at as f32 * 2.0 - side as f32) / side as f32);
                let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
                let cube = match face / 2 {
                    0 => [sign, u, v * sign],
                    1 => [v * sign, sign, u],
                    _ => [u, v * sign, sign],
                };
                let way = Vec3::from(cube).normalize();
                let rough = (way.x * 23.0).sin() * (way.y * 19.0).sin() * (way.z * 29.0).sin();
                mesh.vertices.push(Vertex {
                    position: ((way * (1.0 + 0.05 * rough) * 4096.0).round() / 4096.0).to_array(),
                    normal: 0,
                    uv: [0.0; 2],
                });
            }
        }
        for y in 0..side {
            for x in 0..side {
                let at = start + y * (side + 1) + x;
                let row = side + 1;
                mesh.indices
                    .extend([at, at + 1, at + row + 1, at, at + row + 1, at + row]);
            }
        }
    }
    mesh
}

fn open_edges(meshes: &[Mesh]) -> usize {
    let mut edges: HashMap<_, i32> = HashMap::new();
    for mesh in meshes {
        for corners in mesh.indices.as_chunks::<3>().0 {
            let places = corners.map(|corner| mesh.vertices[corner as usize].position.map(f32::to_bits));
            for side in 0..3 {
                let (from, to) = (places[side], places[(side + 1) % 3]);
                *edges.entry((from.min(to), from.max(to))).or_default() += from.cmp(&to) as i32;
            }
        }
    }
    edges.values().filter(|sum| **sum != 0).count()
}

fn parted(mesh: &Mesh, count: usize) -> Vec<Mesh> {
    let (triangles, _) = mesh.indices.as_chunks::<3>();
    let own = |corners: &[u32; 3]| {
        let place = |corner: u32| Vec3::from(mesh.vertices[corner as usize].position);
        let middle: Vec3 = corners.iter().map(|corner| place(*corner)).sum();
        ((middle.y.atan2(middle.x) + 3.2) * 4.0) as usize % count
    };
    let part = |index: usize| {
        let indices: Vec<u32> = triangles
            .iter()
            .filter(|corners| own(corners) == index)
            .flatten()
            .copied()
            .collect();
        compact(mesh, &indices)
    };
    (0..count).map(part).collect()
}

#[test]
fn every_cut_through_the_detail_is_closed() {
    closed_everywhere(1);
}

#[test]
fn materials_meet_without_a_gap_in_every_cut() {
    closed_everywhere(3);
}

fn closed_everywhere(count: usize) {
    let mut mesh = ball(200);
    snap(&mut mesh);
    assert_eq!(open_edges(std::slice::from_ref(&mesh)), 0, "the source");
    let path = std::env::temp_dir().join(format!("thrust-carving-{count}-{}.bin", std::process::id()));
    std::fs::write(&path, carve_parts(parted(&mesh, count)).unwrap()).unwrap();
    let carving = Carving::open(&path).unwrap();
    assert_eq!(carving.triangles(), 480_000);
    for index in 0..carving.root() {
        let group = carving.group(index);
        for above in carving.coarser(index) {
            let above = carving.group(*above);
            let away = Vec3::from(above.center).distance(Vec3::from(group.center));
            assert!(above.error > group.error && above.radius >= away + group.radius);
        }
        assert!(!carving.coarser(index).is_empty());
    }
    let eye = Vec3::new(1.3, 0.2, 0.1);
    for limit in [f32::INFINITY, 0.1, 0.01, 0.003, 0.0] {
        let refined = |index: u32| {
            let group = carving.group(index);
            let away = (Vec3::from(group.center).distance(eye) - group.radius).max(0.01);
            index == carving.root() || group.error / away > limit
        };
        let mut shown = Vec::new();
        for index in (0..=carving.root()).filter(|index| refined(*index)) {
            let meshes = carving.read(index).unwrap();
            let own = meshes.into_iter().zip(carving.patches(index));
            shown.extend(
                own.filter(|(_, patch)| patch.finer == NONE || !refined(patch.finer))
                    .map(|own| own.0),
            );
        }
        let triangles: usize = shown.iter().map(Mesh::triangle_count).sum();
        assert_eq!(open_edges(&shown), 0, "{limit} with {triangles} triangles");
        if limit == 0.0 {
            assert_eq!(triangles, 480_000);
        }
        if limit == f32::INFINITY {
            assert!(triangles < 4000 * count, "{triangles}");
        }
    }
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_damaged_carving_does_no_harm() {
    let mut mesh = ball(12);
    snap(&mut mesh);
    let path = std::env::temp_dir().join(format!("thrust-hurt-{}.bin", std::process::id()));
    thrust_counting::harm(&carve(mesh).unwrap(), 400, 1 << 24, |bytes| {
        std::fs::write(&path, bytes).unwrap();
        if let Ok(carving) = Carving::open(&path) {
            for index in 0..=carving.root() {
                carving.patches(index);
                let _ = carving.read(index);
            }
        }
    });
    std::fs::remove_file(&path).unwrap();
}
