mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicUsize, Ordering};
use support::scene::{ball, placed};
use support::{Stage, Timing, asked, cache, difference};
use thrust_animation::Pose;
use thrust_asset::{Bind, Influence, Joint, Local, Mesh, MorphDelta, Skeleton, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Random, Result};
use thrust_gl::{Environment, Material, Motion, Quality, SceneDesc, SceneMesh, SceneRoom, Skin, SkinPart};
use thrust_platform::GlFlavor;

const BONES: usize = 24;
const RINGS: usize = 96;
const SIDES: usize = 32;
const HEIGHT: f32 = 2.4;
const CROWD: usize = 100;
const ALIVE: usize = 8000;
const PER_FRAME: usize = 1000;

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }
}

fn skeleton() -> Skeleton {
    let step = HEIGHT / BONES as f32;
    let joint = |index: usize| Joint {
        name: String::new(),
        parent: index.checked_sub(1),
        rest: Local {
            position: Vec3::Y * if index == 0 { 0.0 } else { step },
            ..Local::IDENTITY
        },
    };
    let bind = |joint: usize| Bind {
        joint,
        inverse: Affine3A::from_translation(-Vec3::Y * step * joint as f32),
    };
    Skeleton {
        joints: (0..BONES).map(joint).collect(),
        binds: (0..BONES).map(bind).collect(),
        morphs: vec![0.0],
    }
}

fn tentacle() -> (Mesh, SkinPart) {
    let mut mesh = Mesh::default();
    let mut part = SkinPart {
        morphs: vec![Vec::new()],
        ..SkinPart::default()
    };
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        let radius = 0.28 * (1.0 - up * 0.85);
        let along = (up * BONES as f32 - 0.5).max(0.0);
        let bone = (along as usize).min(BONES - 1);
        let next = (bone + 1).min(BONES - 1);
        let second = ((along - bone as f32).clamp(0.0, 1.0) * 65535.0) as u16;
        for side in 0..=SIDES {
            let angle = side as f32 / SIDES as f32 * TAU;
            let out = vec3(angle.cos(), 0.0, angle.sin());
            mesh.vertices.push(Vertex {
                position: (out * radius + Vec3::Y * up * HEIGHT).to_array(),
                normal: encode_normal(out.to_array()),
                uv: [angle, up],
            });
            part.influences.push(Influence {
                binds: [bone as u16, next as u16, 0, 0],
                weights: [u16::MAX - second, second, 0, 0],
            });
            let bulge = (-(up - 0.5).powi(2) * 60.0).exp() * 0.3;
            part.morphs[0].push(MorphDelta {
                position: (out * bulge).to_array(),
                normal: 511 | 511 << 10 | 511 << 20,
            });
        }
    }
    let row = SIDES as u32 + 1;
    for corner in (0..RINGS as u32).flat_map(|ring| (0..SIDES as u32).map(move |side| ring * row + side)) {
        let above = corner + row;
        mesh.indices
            .extend([corner, above, corner + 1, corner + 1, above, above + 1]);
    }
    (mesh, part)
}

fn bend(pose: &mut Pose, time: f32, phase: f32) {
    for (index, joint) in pose.joints.iter_mut().enumerate().skip(1) {
        let wave = (time * 2.0 + phase + index as f32 * 0.35).sin() * 0.11;
        joint.rotation = Quat::from_rotation_z(wave) * Quat::from_rotation_x(wave * 0.6);
    }
    pose.morphs[0] = 0.5 + 0.5 * (time * 1.7 + phase).sin();
}

fn deform(mesh: &Mesh, part: &SkinPart, bones: &[Affine3A], weight: f32) -> Mesh {
    let mut output = mesh.clone();
    for (index, vertex) in output.vertices.iter_mut().enumerate() {
        let influence = part.influences[index];
        let rest = Vec3::from(vertex.position) + Vec3::from(part.morphs[0][index].position) * weight;
        let normal = vec3(vertex.uv[0].cos(), 0.0, vertex.uv[0].sin());
        let (mut place, mut turned) = (Vec3::ZERO, Vec3::ZERO);
        for (bone, weight) in influence.binds.iter().zip(influence.weights) {
            let share = f32::from(weight) / 65535.0;
            place += bones[usize::from(*bone)].transform_point3(rest) * share;
            turned += bones[usize::from(*bone)].transform_vector3(normal) * share;
        }
        vertex.position = place.to_array();
        vertex.normal = encode_normal(turned.normalize().to_array());
    }
    output
}

fn single(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    }
}

fn ground() -> SceneDesc {
    let mut floor = Mesh::default();
    floor.quad(
        [
            [-60.0, 0.0, 60.0],
            [60.0, 0.0, 60.0],
            [60.0, 0.0, -60.0],
            [-60.0, 0.0, -60.0],
        ],
        [[0.0; 2]; 4],
        [0.0, 1.0, 0.0],
    );
    let color = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    SceneDesc {
        materials: vec![color([0.4; 3], 0.9), color([0.7, 0.25, 0.15], 0.5)],
        meshes: vec![single(0, floor)],
        instances: vec![placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still)],
        ..SceneDesc::default()
    }
}

fn with_actors(mesh: Mesh, skin: Option<SkinPart>, places: &[Vec3]) -> SceneDesc {
    let mut desc = ground();
    desc.meshes.push(single(1, mesh));
    let actors = places
        .iter()
        .map(|place| placed(1, *place, 0.0, 1.0, Motion::Still));
    desc.instances.extend(actors);
    desc.skins.extend(skin.map(|part| Skin {
        mesh: 1,
        bones: BONES,
        morphs: 1,
        parts: vec![part],
    }));
    desc
}

fn animate(stage: &mut Stage, skeleton: &Skeleton, pose: &mut Pose, instance: usize, time: f32) {
    bend(pose, time, instance as f32 * 1.3);
    if let Some(actor) = stage.renderer.actor(instance) {
        pose.matrices(skeleton, actor.bones);
        actor.morphs.copy_from_slice(&pose.morphs);
    }
}

fn settled(stage: &mut Stage, desc: &SceneDesc, name: &str) -> Result<Vec<u8>> {
    stage.load(desc)?;
    stage.draw(None)?;
    stage.picture(name)
}

fn same(what: &str, same: f32, other: f32) -> Result<()> {
    println!("{what}: {same:.3}, control {other:.3}");
    if same > 0.1 || other < same * 10.0 + 0.2 {
        return Err(Error::new("moving.picture", what.to_string()));
    }
    Ok(())
}

fn actors(stage: &mut Stage) -> Result<()> {
    let skeleton = skeleton();
    let (mesh, part) = tentacle();
    let mut pose = Pose::rest(&skeleton);
    stage.eye = vec3(0.0, 2.0, 5.0);
    stage.target = vec3(0.0, 1.2, 0.0);
    let mut bones = [Affine3A::IDENTITY; BONES];
    bend(&mut pose, 0.4, 1.3);
    pose.matrices(&skeleton, &mut bones);
    let fixed = deform(&mesh, &part, &bones, pose.morphs[0]);
    let cpu = settled(stage, &with_actors(fixed, None, &[Vec3::ZERO]), "actor-cpu")?;
    let rest = settled(
        stage,
        &with_actors(mesh.clone(), None, &[Vec3::ZERO]),
        "actor-rest",
    )?;
    stage.load(&with_actors(mesh.clone(), Some(part.clone()), &[Vec3::ZERO]))?;
    animate(stage, &skeleton, &mut pose, 1, 0.4);
    stage.draw(None)?;
    let gpu = stage.picture("actor-gpu")?;
    same(
        "pose on the GPU against the CPU",
        difference(&cpu, &gpu),
        difference(&cpu, &rest),
    )?;

    let far = Affine3A::from_translation(Vec3::X * 40.0);
    if let Some(actor) = stage.renderer.actor(1) {
        actor.bones.iter_mut().for_each(|bone| *bone = far * *bone);
    }
    stage.draw(None)?;
    stage.renderer.guide(1, Some(far.inverse()));
    stage.draw(None)?;
    let moved = stage.picture("actor-moved")?;
    same(
        "a moved actor with a far pose",
        difference(&gpu, &moved),
        difference(&gpu, &rest),
    )?;

    let side = CROWD.isqrt();
    let spot = |index: usize| {
        vec3(
            (index % side) as f32 * 1.4 - 6.3,
            0.0,
            (index / side) as f32 * -1.4,
        )
    };
    let places: Vec<_> = (0..CROWD).map(spot).collect();
    stage.eye = vec3(0.0, 5.0, 9.0);
    stage.target = vec3(0.0, 0.5, -4.0);
    stage.load(&with_actors(mesh, Some(part), &places))?;
    let mut timing = Timing::default();
    for frame in 0..360 {
        let time = stage.time();
        for instance in 1..=CROWD {
            animate(stage, &skeleton, &mut pose, instance, time);
        }
        stage.draw((frame >= 60).then_some(&mut timing))?;
    }
    timing.report(&format!("{CROWD} actors, {} triangles each", RINGS * SIDES * 2));
    stage.picture("crowd").map(|_| ())
}

fn spawning(stage: &mut Stage) -> Result<()> {
    let spots = [vec3(-1.6, 1.0, 0.0), vec3(1.6, 1.0, 0.0), vec3(0.0, 1.0, -3.0)];
    stage.eye = vec3(0.0, 3.0, 8.0);
    stage.target = Vec3::Y;
    let blue = Material {
        color: [0.2, 0.4, 0.8],
        roughness: 0.4,
        ..Material::default()
    };
    let mut fixed = ground();
    fixed.materials.push(blue.clone());
    fixed.meshes.push(single(2, ball(24)));
    for (index, spot) in spots.into_iter().enumerate() {
        let motion = if index == 2 { Motion::Guided } else { Motion::Still };
        fixed.instances.push(placed(1, spot, 0.0, 1.0, motion));
    }
    stage.load(&fixed)?;
    let guided = placed(1, spots[2], 0.0, 1.0, Motion::Still).transform;
    stage.draw(None)?;
    let loaded = stage.picture("loaded")?;

    let mut desc = ground();
    desc.room = SceneRoom {
        lamps: 0,
        decals: 0,
        instances: 4,
        meshes: 1,
        parts: 1,
        materials: 1,
        megabytes: 4,
        upload_megabytes: 2,
    };
    let before = settled(stage, &desc, "before")?;
    let renderer = &mut stage.renderer;
    let material = renderer.add_material(&blue)?;
    let mesh = renderer.add_mesh(&single(material, ball(24)))?;
    for spot in &spots[..2] {
        renderer.add_instance(&placed(mesh, *spot, 0.0, 1.0, Motion::Still))?;
    }
    let last = renderer.add_instance(&placed(mesh, Vec3::Y * -9.0, 0.0, 1.0, Motion::Guided))?;
    let gone = renderer.add_instance(&placed(mesh, vec3(0.0, 1.0, 3.0), 0.0, 1.0, Motion::Still))?;
    renderer.remove_instance(gone)?;
    renderer.guide(last, Some(guided));
    if renderer.remove_instance(gone).is_ok() || renderer.remove_mesh(mesh).is_ok() {
        return Err(Error::new("moving.ids", "an old id or a used mesh was accepted"));
    }
    stage.draw(None)?;
    let spawned = stage.picture("spawned")?;
    same(
        "spawned scene against the loaded one",
        difference(&loaded, &spawned),
        difference(&loaded, &before),
    )
}

fn flexible(stage: &mut Stage) -> Result<()> {
    stage.eye = vec3(0.0, 3.0, 8.0);
    stage.target = Vec3::Y;
    let raised = |height: f32| {
        let mut mesh = ball(24);
        for vertex in &mut mesh.vertices {
            vertex.position[1] += height;
        }
        mesh
    };
    let scene = |mesh: Mesh, flexible| {
        let mut desc = ground();
        desc.meshes.push(SceneMesh {
            parts: vec![(1, mesh)],
            flexible,
        });
        desc.instances
            .push(placed(1, Vec3::ZERO, 0.0, 1.0, Motion::Still));
        desc
    };
    let fixed = settled(stage, &scene(raised(1.5), false), "flexible-fixed")?;
    let low = settled(stage, &scene(raised(1.0), true), "flexible-low")?;
    if let Some(vertices) = stage.renderer.pose(1, 0) {
        vertices.copy_from_slice(&raised(1.5).vertices);
    }
    stage.draw(None)?;
    let posed = stage.picture("flexible-posed")?;
    same(
        "changed vertices against a fixed mesh",
        difference(&fixed, &posed),
        difference(&fixed, &low),
    )?;
    stage.renderer.change_quality(Quality::phone())?;
    settled(stage, &scene(raised(1.0), true), "flexible-phone")?;
    let phone = stage.renderer.memory();
    stage.renderer.change_quality(Quality::desktop())?;
    println!("memory at phone quality {phone:?}");
    Ok(())
}

fn churn(stage: &mut Stage) -> Result<()> {
    let mut desc = ground();
    desc.meshes.push(single(1, ball(8)));
    desc.room = SceneRoom {
        lamps: 0,
        decals: 0,
        instances: ALIVE + PER_FRAME,
        meshes: 4,
        parts: 4,
        materials: 0,
        megabytes: 4,
        upload_megabytes: 4,
    };
    stage.load(&desc)?;
    stage.eye = vec3(0.0, 14.0, 34.0);
    let mut random = Random::new(7);
    let mut alive = VecDeque::with_capacity(ALIVE + PER_FRAME);
    let mut timing = Timing::default();
    timing.cpu.reserve(1000);
    timing.gpu.reserve(1000);
    let (mut memory, mut count) = (Vec::with_capacity(8), 0);
    for frame in 0..400 {
        if frame == 100 {
            count = ALLOCATIONS.load(Ordering::Relaxed);
        }
        for _ in 0..PER_FRAME {
            let spot = vec3(
                random.unit() * 60.0 - 30.0,
                random.unit() * 6.0,
                random.unit() * -50.0,
            );
            let instance = placed(1, spot, 0.0, 0.12, Motion::Still);
            alive.push_back(stage.renderer.add_instance(&instance)?);
        }
        while alive.len() > ALIVE {
            if let Some(id) = alive.pop_front() {
                stage.renderer.remove_instance(id)?;
            }
        }
        stage.draw((frame >= 100).then_some(&mut timing))?;
        if frame % 100 == 99 {
            memory.push(stage.renderer.memory());
        }
    }
    let count = ALLOCATIONS.load(Ordering::Relaxed) - count;
    timing.report(&format!(
        "{PER_FRAME} instances added and removed a frame, {ALIVE} alive"
    ));
    println!("heap allocations in 300 frames: {count}");
    if memory.iter().any(|entry| *entry != memory[0]) || count > 0 {
        return Err(Error::new("moving.memory", "memory grows or frames allocate"));
    }
    for round in 0..200 {
        let mesh = stage.renderer.add_mesh(&single(1, ball(20 + round % 12)))?;
        stage.renderer.remove_mesh(mesh)?;
    }
    stage.picture("churn").map(|_| ())
}

fn main() -> Result<()> {
    let flavor = if asked("--es") {
        GlFlavor::Embedded
    } else {
        GlFlavor::Desktop
    };
    let folder = cache("gl-moving")?;
    let mut stage = Stage::new(folder, flavor, Quality::desktop(), !asked("--measure"))?;
    stage.environment = Environment {
        hour: 11.0,
        cloud_cover: 0.1,
        wind_heading: [1.0, 0.0],
        ..Environment::default()
    };
    actors(&mut stage)?;
    spawning(&mut stage)?;
    flexible(&mut stage)?;
    churn(&mut stage)?;
    stage.finish()
}
