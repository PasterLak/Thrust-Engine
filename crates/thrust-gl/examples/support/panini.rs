use super::scene::{ball, block, placed};
use super::{SIZE, Stage, Timing, asked, difference};
use thrust_asset::Mesh;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_counting::allocations;
use thrust_raster::{
    Backend, Effects, Environment, Material, MaterialId, Motion, Panini, Quality, SceneDesc, SceneMesh,
};

const SPAN: f32 = 2.094_395;
const RED: Vec3 = vec3(3.4, 1.7, 3.3);
const EYE: Vec3 = vec3(0.0, 1.7, 6.0);
const SETTLED: u32 = 8;
const SHARP: f32 = 1.5;

fn tiles(odd: i32) -> Mesh {
    let mut mesh = Mesh::default();
    for (x, z) in (-12..12).flat_map(|x| (-30..12).map(move |z| (x, z))) {
        if (x + z) & 1 == odd {
            let low = vec3(x as f32, -0.2, z as f32);
            block(&mut mesh, low, low + vec3(1.0, 0.2, 1.0), 1.0);
        }
    }
    mesh
}

fn hall() -> Mesh {
    let mut mesh = Mesh::default();
    let mut around = |middle: Vec3, half: Vec3| block(&mut mesh, middle - half, middle + half, 1.0);
    for step in 0..11 {
        let z = 6.0 - step as f32 * 3.0;
        for side in [-4.6, 4.6] {
            around(vec3(side, 0.12, z), vec3(0.45, 0.13, 0.45));
            around(vec3(side, 2.2, z), vec3(0.3, 2.2, 0.3));
        }
        around(vec3(0.0, 5.15, z), vec3(5.0, 0.15, 0.15));
    }
    for side in [-4.6, 4.6] {
        around(vec3(side, 4.7, -12.0), vec3(0.45, 0.3, 19.0));
    }
    for spot in balls() {
        around(vec3(spot.x, 0.6, spot.z), vec3(0.25, 0.6, 0.25));
    }
    mesh
}

fn balls() -> impl Iterator<Item = Vec3> {
    (0..6).flat_map(|step| [-1.0, 1.0].map(|side| vec3(RED.x * side, RED.y, RED.z - step as f32 * 3.0)))
}

fn scene() -> SceneDesc {
    let color = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let materials = vec![
        color([0.62, 0.6, 0.55], 0.8),
        color([0.12, 0.13, 0.15], 0.6),
        color([0.7, 0.66, 0.58], 0.9),
        color([0.1, 0.25, 0.55], 0.5),
        Material {
            emissive: 1.5,
            ..color([0.8, 0.02, 0.02], 0.9)
        },
    ];
    let shapes = [tiles(0), tiles(1), hall(), ball(48), ball(48)];
    let meshes = shapes.into_iter().enumerate();
    let still = |mesh, place, size| placed(mesh, place, 0.0, size, Motion::Still);
    let mut instances: Vec<_> = (0..3).map(|mesh| still(mesh, Vec3::ZERO, 1.0)).collect();
    instances.extend(balls().map(|spot| still(3 + usize::from(spot == RED), spot, 0.5)));
    SceneDesc {
        materials,
        meshes: meshes
            .map(|(material, mesh)| SceneMesh::new(MaterialId(material), mesh))
            .collect(),
        instances,
        ..SceneDesc::default()
    }
}

fn red_box(pixels: &[u8]) -> [Vec2; 2] {
    let red = pixels.as_chunks::<4>().0.iter().enumerate();
    let red = red.filter(|(_, [r, g, b, _])| *r > 60 && *r / 3 > *g && *r / 3 > *b);
    let empty = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    let (low, high) = red.fold(empty, |(low, high), (index, _)| {
        let index = index as u32;
        let spot = vec2((index % SIZE[0]) as f32, (index / SIZE[0]) as f32);
        (low.min(spot), high.max(spot + Vec2::ONE))
    });
    [(low + high) * 0.5, high - low]
}

fn expect(holds: bool, reason: &'static str) -> Result<()> {
    if holds {
        println!("ok {reason}");
        return Ok(());
    }
    Err(Error::new("panini.example", format!("failed: {reason}")))
}

fn bend<B: Backend>(stage: &mut Stage<B>, strength: f32, horizontal_fov: f32) {
    stage.renderer.set_effects(Effects {
        panini: strength,
        ..Effects::default()
    });
    stage.fov = Some(Panini { strength }.vertical_fov(horizontal_fov, SIZE));
}

fn picture<B: Backend>(stage: &mut Stage<B>, name: &str) -> Result<Vec<u8>> {
    stage.frame = 0;
    (0..SETTLED).try_for_each(|_| stage.draw(None))?;
    stage.picture(name)
}

fn measure<B: Backend>(stage: &mut Stage<B>, label: &str) -> Result<()> {
    let mut timing = Timing::default();
    (0..60).try_for_each(|_| stage.draw(None))?;
    (0..400).try_for_each(|_| stage.draw(Some(&mut timing)))?;
    timing.report(label);
    println!("  {:?}", stage.renderer.memory());
    Ok(())
}

pub fn run<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    stage.load(&scene())?;
    (stage.eye, stage.target) = (EYE, EYE + Vec3::NEG_Z);
    stage.environment = Environment {
        hour: 11.0,
        cloud_cover: 0.1,
        wind: 0.0,
        ..Environment::default()
    };
    if asked("--measure") {
        for (label, strength) in [("perspective", 0.0), ("panini", 1.0), ("perspective", 0.0)] {
            bend(stage, strength, SPAN);
            measure(stage, label)?;
        }
        return stage.finish();
    }
    bend(stage, 0.0, SPAN);
    let plain = picture(stage, "perspective-120")?;
    bend(stage, 0.5, SPAN);
    picture(stage, "panini-120-half")?;
    bend(stage, 1.0, SPAN);
    let bent = picture(stage, "panini-120")?;
    let [center, sides] = red_box(&bent);
    let [_, stretched] = red_box(&plain);
    let output = vec2(SIZE[0] as f32, SIZE[1] as f32);
    let place = stage.renderer.place(&stage.view(), RED).unwrap_or(Vec2::ZERO) * output;
    println!("red ball at {center}, expected {place}, panini {sides}, perspective {stretched}");
    expect(
        center.distance(place) < 4.0,
        "a ball is where Renderer::place expects it",
    )?;
    expect(
        (sides.x / sides.y - 1.0).abs() < 0.05 && stretched.x / stretched.y > 1.3,
        "a ball near the edge stays round",
    )?;
    let before = allocations();
    (0..60).try_for_each(|_| stage.draw(None))?;
    expect(allocations() == before, "no allocation per frame")?;
    bend(stage, 1.0, 3.0);
    expect(stage.draw(None).is_err(), "too wide a picture is refused")?;
    bend(stage, 0.0, SPAN);
    let apart = difference(&plain, &picture(stage, "perspective-again")?);
    println!("perspective again differs by {apart:.3}");
    expect(apart < 0.1, "perspective is the same afterwards")?;
    let quality = stage.renderer.quality();
    stage.renderer.change_quality(Quality {
        render_scale: SHARP,
        ..quality
    })?;
    stage.load(&scene())?;
    bend(stage, 1.0, SPAN);
    let sharp = picture(stage, "panini-120-sharp")?;
    let apart = difference(&bent, &sharp);
    println!("render scale {SHARP} differs by {apart:.3}");
    expect(apart < 1.0, "a larger render scale only sharpens")?;
    bend(stage, 1.0, 2.6);
    picture(stage, "panini-150-sharp")?;
    stage.finish()
}
