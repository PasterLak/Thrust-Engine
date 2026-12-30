use super::*;
use std::collections::BTreeMap;
use thrust_asset::{Vertex, carve};

const SIDE: u32 = 512;

#[derive(Default)]
struct Host {
    held: BTreeMap<usize, (Mesh, bool)>,
    next: usize,
    calls: usize,
}

impl DetailHost for Host {
    type Kept = usize;

    fn prepare(&mut self, _: usize, patch: &Mesh) -> Result<Option<usize>> {
        self.calls += 1;
        if self.calls.is_multiple_of(7) {
            return Ok(None);
        }
        self.next += 1;
        self.held.insert(self.next, (patch.clone(), false));
        Ok(Some(self.next))
    }

    fn show(&mut self, _: usize, kept: &mut usize, shown: bool) -> Result<()> {
        let held = self
            .held
            .get_mut(kept)
            .ok_or_else(|| Error::new("test", "gone"))?;
        assert_ne!(held.1, shown);
        held.1 = shown;
        Ok(())
    }

    fn release(&mut self, _: usize, kept: usize) -> Result<()> {
        let held = self.held.remove(&kept);
        assert_eq!(held.map(|held| held.1), Some(false));
        Ok(())
    }
}

fn sheet() -> Mesh {
    let mut mesh = Mesh::default();
    for index in 0..(SIDE + 1).pow(2) {
        let [x, z] = [index % (SIDE + 1), index / (SIDE + 1)].map(|at| at as f32 / 8.0);
        mesh.vertices.push(Vertex {
            position: [x, (x * 1.7).sin() * (z * 1.3).cos() * 0.6, z],
            ..Vertex::default()
        });
    }
    for index in 0..SIDE * SIDE {
        let at = index / SIDE * (SIDE + 1) + index % SIDE;
        let below = at + SIDE + 1;
        mesh.indices.extend([at, below, at + 1, at + 1, below, below + 1]);
    }
    mesh
}

fn covered(host: &Host) -> f64 {
    let mut area = 0.0;
    for (mesh, _) in host.held.values().filter(|held| held.1) {
        for corners in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = corners.map(|corner| {
                let at = mesh.vertices[corner as usize].position;
                [f64::from(at[0]), f64::from(at[2])]
            });
            area += ((b[1] - a[1]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[1] - a[1])) / 2.0;
        }
    }
    area
}

#[test]
fn a_flight_never_opens_a_hole_and_stays_within_its_memory() {
    let path = std::env::temp_dir().join(format!("thrust-detail-{}.bin", std::process::id()));
    std::fs::write(&path, carve(sheet()).unwrap()).unwrap();
    let carving = Arc::new(Carving::open(&path).unwrap());
    let desc = DetailDesc {
        pixels: 0.5,
        triangles: 200_000,
        threads: 2,
        per_frame: 12,
    };
    let mut detail = Detail::new(desc).unwrap();
    let mut host = Host::default();
    detail.add(carving.clone(), Affine3A::IDENTITY);
    let whole = f64::from(SIDE / 8).powi(2);
    let mut view = DetailView {
        eye: Vec3::new(32.0, 3000.0, 32.0),
        forward: Vec3::NEG_Y,
        half_angle: 0.7,
        pixels_per_radian: 700.0,
    };
    detail.finish(&view, &mut host).unwrap();
    let far = detail.stats();
    assert!(far.shown_triangles < 20_000, "{far:?}");
    let mut most = 0;
    for step in 0..600 {
        let along = step as f32 / 600.0;
        view.eye = Vec3::new(along * 64.0, 1.5, 32.0 + (along * 20.0).sin() * 25.0);
        view.forward = Vec3::new((along * 30.0).cos(), 0.0, (along * 30.0).sin());
        detail.follow(&view, &mut host).unwrap();
        if step % 50 == 0 {
            detail.finish(&view, &mut host).unwrap();
        }
        let stats = detail.stats();
        most = most.max(stats.shown_triangles);
        assert!(stats.resident_triangles <= desc.triangles, "{stats:?}");
        let held: usize = host.held.values().map(|held| held.0.triangle_count()).sum();
        assert!(held <= desc.triangles);
        let covered = covered(&host);
        assert!(
            (covered - whole).abs() < whole * 1e-3,
            "{covered} of {whole} in step {step}"
        );
    }
    assert!(most > far.shown_triangles * 4, "{most}");
    detail.clear(&mut host).unwrap();
    assert!(host.held.is_empty());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_file_that_vanished_is_an_error_every_time_and_never_a_wait() {
    let path = std::env::temp_dir().join(format!("thrust-vanished-{}.bin", std::process::id()));
    std::fs::write(&path, carve(sheet()).unwrap()).unwrap();
    let carving = Arc::new(Carving::open(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    let desc = DetailDesc {
        pixels: 0.5,
        triangles: 200_000,
        threads: 2,
        per_frame: 12,
    };
    let mut detail = Detail::new(desc).unwrap();
    detail.add(carving, Affine3A::IDENTITY);
    let view = DetailView {
        eye: Vec3::new(32.0, 3000.0, 32.0),
        forward: Vec3::NEG_Y,
        half_angle: 0.7,
        pixels_per_radian: 700.0,
    };
    for _ in 0..200 {
        let error = detail.finish(&view, &mut Host::default()).unwrap_err();
        assert_eq!(error.code, "asset.carving");
        assert!(detail.resident <= detail.waiting * 5000);
    }
}
