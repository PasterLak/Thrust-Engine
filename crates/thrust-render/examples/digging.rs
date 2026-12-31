mod support;

use std::collections::HashMap;
use std::time::Instant;
use support::{Stage, changed, colored};
use thrust_asset::{Mesh, save_png};
use thrust_core::math::{Affine3A, DVec3, Quat, Vec3, dvec3, vec3};
use thrust_core::{Error, Random, Result};
use thrust_physics::{BodyDesc, RigidBodies, Shape};
use thrust_render::{
    Instance, InstanceId, Lamp, Material, MaterialFlags, MaterialId, MeshId, Motion, SceneDesc, SceneMesh,
    SceneRoom, Visibility,
};
use thrust_voxel::{Brush, Built, Key, Look, Loose, Sample, Soil, SoilDesc};

const GRASS: u8 = 1;
const EARTH: u8 = 2;
const STONE: u8 = 3;
const LAYERS: usize = 8;
const REACH: f32 = 24.0;
const PICTURE: u32 = 256;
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

type Ground = (DVec3, Vec<Vec3>, Vec<[u32; 3]>);

#[derive(Default)]
struct Shown {
    chunks: HashMap<Key, [usize; 2]>,
    old: Vec<(usize, usize)>,
    frame: usize,
}

impl Shown {
    fn show(&mut self, stage: &mut Stage, built: Built) -> Result<()> {
        if let Some([instance, mesh]) = self.chunks.remove(&built.key) {
            stage.renderer.remove_instance(InstanceId(instance))?;
            self.old.push((self.frame, mesh));
        }
        if built.parts.is_empty() {
            return Ok(());
        }
        let shown = add(stage, built.parts, built.corner, false)?;
        self.chunks.insert(built.key, shown);
        Ok(())
    }

    fn renew(&mut self, stage: &mut Stage, soil: &mut Soil) -> Result<()> {
        while let Some(task) = soil.next_task() {
            let built = task.build();
            if soil.accept(&built) {
                self.show(stage, built)?;
            }
        }
        Ok(())
    }

    fn draw(&mut self, stage: &mut Stage) -> Result<()> {
        stage.draw(None)?;
        self.frame += 1;
        let (frame, mut kept) = (self.frame, Vec::new());
        for (born, mesh) in self.old.drain(..) {
            if frame > born + 8 {
                stage.renderer.remove_mesh(&mut stage.gpu, MeshId(mesh))?;
            } else {
                kept.push((born, mesh));
            }
        }
        self.old = kept;
        Ok(())
    }
}

fn add(stage: &mut Stage, parts: Vec<(u8, Mesh)>, place: DVec3, moves: bool) -> Result<[usize; 2]> {
    let parts = parts.into_iter();
    let material = MaterialId(LAYERS + usize::from(moves));
    let mesh = SceneMesh {
        parts: parts.map(|(_, mesh)| (material, mesh)).collect(),
        flexible: false,
    };
    let mesh = stage.renderer.add_mesh(&mut stage.gpu, &mesh)?;
    let instance = stage.renderer.add_instance(&Instance {
        mesh,
        transform: Affine3A::from_translation(place.as_vec3()),
        visibility: Visibility::Solid,
        motion: if moves { Motion::Guided } else { Motion::Still },
    })?;
    Ok([instance.0, mesh.0])
}

fn paint(stage: &Stage, name: &str, colors: [[f32; 3]; 2], cells: u32) -> Result<()> {
    let mut random = Random::new(cells.into());
    let mut heights = vec![0.0_f32; (PICTURE * PICTURE) as usize];
    for (octave, strength) in [(1, 0.5), (2, 0.3), (6, 0.2)] {
        let side = (cells * octave) as usize;
        let dots: Vec<f32> = (0..side * side).map(|_| random.unit()).collect();
        for (index, height) in heights.iter_mut().enumerate() {
            let place = |along: usize| along as f32 / PICTURE as f32 * side as f32;
            let (x, y) = (place(index % PICTURE as usize), place(index / PICTURE as usize));
            let smooth = |part: f32| part * part * (3.0 - 2.0 * part);
            let dot = |dx: usize, dy: usize| dots[(y as usize + dy) % side * side + (x as usize + dx) % side];
            let (u, v) = (smooth(x.fract()), smooth(y.fract()));
            let low = dot(0, 0) + (dot(1, 0) - dot(0, 0)) * u;
            let high = dot(0, 1) + (dot(1, 1) - dot(0, 1)) * u;
            *height += (low + (high - low) * v) * strength;
        }
    }
    let save = |name: String, color: &dyn Fn(f32) -> Vec3| {
        let pixels: Vec<u8> = heights
            .iter()
            .flat_map(|height| {
                let color = color(*height).extend(1.0).to_array();
                color.map(|value| (value * 255.0) as u8)
            })
            .collect();
        save_png(&stage.folder.join(name), [PICTURE; 2], &pixels)
    };
    let [low, high] = colors.map(Vec3::from);
    save(format!("{name}.png"), &|height| low.lerp(high, height))?;
    save(format!("{name}.alpha.png"), &Vec3::splat)
}

fn paint_all(stage: &Stage) -> Result<()> {
    paint(stage, "grass", [[0.2, 0.27, 0.1], [0.46, 0.5, 0.24]], 40)?;
    paint(stage, "earth", [[0.27, 0.18, 0.11], [0.56, 0.42, 0.29]], 14)?;
    paint(stage, "stone", [[0.3, 0.3, 0.3], [0.68, 0.66, 0.62]], 6)?;
    paint(stage, "flat", [[0.5, 0.5, 1.0]; 2], 1)
}

fn scene() -> SceneDesc {
    SceneDesc {
        materials: (0..LAYERS)
            .map(|layer| layer_of(["grass", "earth", "stone"][layer.saturating_sub(1).min(2)], layer))
            .chain(
                [MaterialFlags::NONE, MaterialFlags::RELIEF].map(|carried| Material {
                    flags: MaterialFlags::LAYERED | carried,
                    normal: Some("flat.png".into()),
                    height: Some("earth.png".into()),
                    ..colored([1.0; 3], 0.95)
                }),
            )
            .collect(),
        meshes: vec![support::floor(0, 1.0)],
        instances: vec![support::place(0, Vec3::Y * -50.0)],
        lamps: vec![Lamp {
            position: vec3(0.5, 3.0, -11.0),
            radius: 14.0,
            color: vec3(9.0, 5.6, 2.6),
            ..Lamp::default()
        }],
        room: SceneRoom {
            instances: 1024,
            meshes: 1024,
            parts: 1024,
            materials: 0,
            lamps: 0,
            decals: 0,
            megabytes: 192,
            upload_megabytes: 4,
        },
        ..SceneDesc::default()
    }
}

fn layer_of(name: &str, layer: usize) -> Material {
    let relief = if layer == usize::from(GRASS) {
        MaterialFlags::NONE
    } else {
        MaterialFlags::RELIEF
    };
    Material {
        albedo: Some(format!("{name}.png")),
        cutout: true,
        uv_scale: 0.4,
        verge: 0.7,
        flags: relief,
        ..colored([1.0; 3], 0.9)
    }
}

fn fall(stage: &mut Stage, shown: &mut Shown, solids: Vec<Ground>, loose: Vec<Loose>) -> Result<Vec3> {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    for (corner, points, triangles) in solids {
        bodies.add_solid(corner.as_vec3(), points, triangles)?;
    }
    let mut falling = Vec::new();
    for piece in loose {
        let shape = Shape::hull(piece.points()).ok_or_else(|| Error::new("digging.hull", "flat piece"))?;
        let desc = BodyDesc {
            rotation: Quat::IDENTITY,
            position: piece.center.as_vec3(),
            mass: piece.moved.total() * 1800.0,
            friction: 0.8,
            bounce: 0.0,
            drag: 0.2,
            buoyancy: 0.0,
        };
        let body = bodies.add(&shape, desc);
        bodies.release(body, Vec3::ZERO, vec3(0.3, 0.0, 0.2));
        falling.push((body, add(stage, piece.parts, piece.center, true)?[0]));
    }
    let mut last = Vec3::ZERO;
    for _ in 0..240 {
        bodies.advance(1.0 / 60.0, None, |_, _| {});
        for (body, instance) in &falling {
            let place = bodies.place(*body);
            last = place.translation.into();
            stage.renderer.guide(InstanceId(*instance), Some(place));
        }
        shown.draw(stage)?;
    }
    Ok(last)
}

fn show_far(stage: &mut Stage, shown: &mut Shown) -> Result<()> {
    let close = (stage.eye, stage.target);
    (stage.eye, stage.target) = (vec3(20.0, 26.0, 30.0), vec3(-30.0, 0.0, -60.0));
    stage.rewind();
    (0..60).try_for_each(|_| shown.draw(stage))?;
    stage.picture("far")?;
    (stage.eye, stage.target) = close;
    stage.rewind();
    Ok(())
}

fn topple(stage: &mut Stage, soil: &mut Soil, shown: &mut Shown) -> Result<()> {
    let (foot, turn) = (dvec3(-2.6, -1.0, -6.0), Quat::from_rotation_y(0.4));
    let block = |y: f64, half| Brush::Block {
        center: foot + dvec3(0.0, y, 0.0),
        half,
        turn,
    };
    soil.fill(&block(1.0, vec3(0.5, 4.0, 0.5)), STONE)?;
    soil.fill(&block(4.5, vec3(1.5, 0.7, 1.2)), EARTH)?;
    shown.renew(stage, soil)?;
    (0..40).try_for_each(|_| shown.draw(stage))?;
    stage.picture("standing")?;
    let cut = block(2.9, vec3(1.0, 0.3, 1.0));
    soil.dig(&cut, |_| true)?;
    let start = Instant::now();
    let loose = soil.loosen(&cut, 30_000)?;
    let time = start.elapsed().as_secs_f32() * 1e3;
    let volume: f32 = loose.iter().map(|piece| piece.moved.total()).sum();
    let count = loose.len();
    let high = loose.first().map_or(0.0, |piece| piece.center.y as f32);
    let mut solids = Vec::new();
    while let Some(task) = soil.next_task() {
        let built = task.build();
        if let Some((points, triangles)) = built.solid() {
            solids.push((built.corner, points, triangles));
        }
        if soil.accept(&built) {
            shown.show(stage, built)?;
        }
    }
    let low = fall(stage, shown, solids, loose)?.y;
    stage.picture("fallen")?;
    println!("{count} piece of {volume:.1} m³ found in {time:.2} ms, fell from {high:.1} m to {low:.1} m");
    if count != 1 || low > high - 1.0 {
        return Err(Error::new("digging.fall", "the rock did not fall"));
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("digging")?;
    paint_all(&stage)?;
    (stage.eye, stage.target) = (vec3(1.6, 3.4, 2.4), vec3(0.4, 1.7, -8.0));
    stage.load(&scene())?;
    let mut soil = Soil::new(
        SoilDesc {
            levels: 4,
            most_chunks: 4096,
            look: Look::Layered,
            ..SoilDesc::default()
        },
        hills,
    );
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
        shown.renew(&mut stage, &mut soil)?;
        most = most.max(start.elapsed().as_secs_f32() * 1e3);
        shown.draw(&mut stage)?;
    }
    let heap = Brush::Ball {
        center: dvec3(4.5, 0.6, -4.5),
        radius: 1.6,
    };
    soil.fill(&heap, EARTH)?;
    shown.renew(&mut stage, &mut soil)?;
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
    show_far(&mut stage, &mut shown)?;
    topple(&mut stage, &mut soil, &mut shown)?;
    stage.finish()
}
