mod support;

use std::collections::HashMap;
use std::time::Instant;
use support::{Stage, changed, colored};
use thrust_core::math::{Affine3A, DVec3, IVec3, Vec3, dvec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Lamp, Motion, SceneDesc, SceneMesh, SceneRoom, Visibility};
use thrust_voxel::{Brush, Built, Sample, Soil, SoilDesc};

const GRASS: u8 = 1;
const EARTH: u8 = 2;
const STONE: u8 = 3;
const REACH: f32 = 40.0;
const DIGS: usize = 60;

fn hills(place: DVec3) -> Sample {
    let wave = |x: f64, z: f64, long: f64| ((x * 1.3 + z * 0.4) / long).sin() * ((z - x * 0.3) / long).cos();
    let top = wave(place.x, place.z, 11.0) * 3.0
        + wave(place.z, place.x, 3.7) * 0.5
        + ((-place.z - 6.0) * 0.8).clamp(0.0, 9.0);
    let distance = (place.y - top) as f32;
    let layer = distance + wave(place.x, place.y, 2.0) as f32 * 0.3;
    let kind = match layer {
        layer if layer > -0.9 => GRASS,
        layer if layer > -2.2 => EARTH,
        _ => STONE,
    };
    Sample { distance, kind }
}

#[derive(Default)]
struct Shown {
    chunks: HashMap<IVec3, [usize; 2]>,
    old: Vec<(usize, usize)>,
    frame: usize,
}

impl Shown {
    fn show(&mut self, stage: &mut Stage, built: Built) -> Result<()> {
        if let Some([instance, mesh]) = self.chunks.remove(&built.key) {
            stage.renderer.remove_instance(instance)?;
            self.old.push((self.frame, mesh));
        }
        if built.parts.is_empty() {
            return Ok(());
        }
        let parts = built.parts.into_iter();
        let mesh = SceneMesh {
            parts: parts.map(|(kind, mesh)| (usize::from(kind), mesh)).collect(),
            flexible: false,
        };
        let mesh = stage.renderer.add_mesh(&mut stage.gpu, &mesh)?;
        let instance = stage.renderer.add_instance(&Instance {
            mesh,
            transform: Affine3A::from_translation(built.corner.as_vec3()),
            visibility: Visibility::Solid,
            motion: Motion::Still,
        })?;
        self.chunks.insert(built.key, [instance, mesh]);
        Ok(())
    }

    fn draw(&mut self, stage: &mut Stage) -> Result<()> {
        stage.draw(None)?;
        self.frame += 1;
        let (frame, mut kept) = (self.frame, Vec::new());
        for (born, mesh) in self.old.drain(..) {
            if frame > born + 8 {
                stage.renderer.remove_mesh(&mut stage.gpu, mesh)?;
            } else {
                kept.push((born, mesh));
            }
        }
        self.old = kept;
        Ok(())
    }
}

fn scene() -> SceneDesc {
    SceneDesc {
        materials: vec![
            colored([0.5; 3], 0.9),
            colored([0.12, 0.2, 0.05], 0.95),
            colored([0.22, 0.13, 0.07], 0.95),
            colored([0.3, 0.29, 0.28], 0.8),
        ],
        meshes: vec![support::floor(0, 1.0)],
        instances: vec![support::place(0, Vec3::Y * -50.0)],
        lamps: vec![Lamp {
            position: vec3(0.5, 3.0, -11.0),
            radius: 14.0,
            color: vec3(9.0, 5.6, 2.6),
            ..Lamp::default()
        }],
        room: SceneRoom {
            instances: 512,
            meshes: 512,
            parts: 1024,
            materials: 0,
            lamps: 0,
            decals: 0,
            megabytes: 64,
            upload_megabytes: 4,
        },
        ..SceneDesc::default()
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("digging")?;
    (stage.eye, stage.target) = (vec3(1.6, 3.4, 2.4), vec3(0.4, 1.7, -8.0));
    stage.load(&scene())?;
    let mut soil = Soil::new(SoilDesc::default(), hills);
    let mut shown = Shown::default();
    soil.follow(&[DVec3::ZERO], REACH);
    while soil.waiting() > 0 {
        for _ in 0..8 {
            if let Some(built) = soil.next_task().map(|task| task.build())
                && soil.accept(&built)
            {
                shown.show(&mut stage, built)?;
            }
        }
        shown.draw(&mut stage)?;
    }
    (0..60).try_for_each(|_| shown.draw(&mut stage))?;
    let before = stage.picture("before")?;
    let (mut most, mut volume) = (0.0_f32, 0.0);
    for step in 0..DIGS {
        let part = step as f64 / DIGS as f64;
        let start = Instant::now();
        let center = dvec3((part * 5.0).sin() * 1.5, 1.7 + part, -4.0 - part * 14.0);
        let brush = Brush::Ball { center, radius: 1.7 };
        volume += soil.dig(&brush, |_| true)?.total();
        while let Some(task) = soil.next_task() {
            let built = task.build();
            if soil.accept(&built) {
                shown.show(&mut stage, built)?;
            }
        }
        most = most.max(start.elapsed().as_secs_f32() * 1e3);
        shown.draw(&mut stage)?;
    }
    let heap = Brush::Ball {
        center: dvec3(4.5, 0.6, -4.5),
        radius: 1.6,
    };
    soil.fill(&heap, EARTH)?;
    while let Some(task) = soil.next_task() {
        let built = task.build();
        if soil.accept(&built) {
            shown.show(&mut stage, built)?;
        }
    }
    (0..90).try_for_each(|_| shown.draw(&mut stage))?;
    let after = stage.picture("after")?;
    let area = changed(&before, &after, 24).iter().filter(|new| **new).count();
    let share = area as f32 * 400.0 / after.len() as f32;
    println!(
        "{} chunks, {volume:.0} m³ dug, at most {most:.1} ms a dig, {share:.0} % of the picture is new",
        shown.chunks.len()
    );
    if share < 5.0 {
        return Err(Error::new("digging.picture", "the tunnel does not show"));
    }
    stage.finish()
}
