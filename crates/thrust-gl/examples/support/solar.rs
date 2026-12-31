use super::planets::{SUN, Shot, shots, system};
use super::scene::{ball, placed};
use super::{SIZE, Stage, asked};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_raster::{
    Backend, Environment, Globe, InstanceId, Material, MaterialId, Motion, SceneDesc, SceneHost, SceneMesh,
    Space,
};

const FIELD: f64 = 0.9;
const MOST_ERROR: f64 = 0.01;
const EDGE: f64 = 1.5;

fn station() -> SceneDesc {
    let mut ground = Mesh::default();
    ground.quad(
        [
            [-900.0, 0.0, 900.0],
            [900.0, 0.0, 900.0],
            [900.0, 0.0, -900.0],
            [-900.0, 0.0, -900.0],
        ],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        [0.0, 1.0, 0.0],
    );
    let single = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let plain = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    SceneDesc {
        materials: vec![plain([0.13, 0.16, 0.055], 0.95), plain([0.8, 0.3, 0.1], 0.4)],
        meshes: vec![single(MaterialId(0), ground), single(MaterialId(1), ball(24))],
        instances: vec![
            placed(1, Vec3::ZERO, 0.0, 1.0, Motion::Guided),
            placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Guided),
        ],
        ..SceneDesc::default()
    }
}

fn wide(pixels: &[u8]) -> f64 {
    let row = SIZE[1] as usize / 2 * SIZE[0] as usize;
    let bright = |x: usize| {
        let pixel = &pixels[(row + x) * 4..][..3];
        f64::from(*pixel.iter().max().unwrap_or(&0)) / 255.0
    };
    let peak = (0..SIZE[0] as usize).map(bright).fold(0.0, f64::max);
    let low = bright(8);
    (0..SIZE[0] as usize)
        .filter(|x| bright(*x) > (peak + low) * 0.5)
        .count() as f64
}

fn prepare<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    stage.load(&station())?;
    stage.environment = Environment {
        cloud_cover: 0.1,
        ..Environment::default()
    };
    Ok(())
}

fn look<B: Backend>(stage: &mut Stage<B>, globes: &[Globe], shot: &Shot) -> Result<()> {
    let origin = Origin::near(shot.eye);
    stage.renderer.set_origin(origin);
    stage.renderer.set_space(Some(&Space {
        globes: globes.to_vec(),
        star: SUN,
        air: shot.air,
    }))?;
    stage.eye = origin.local(shot.eye);
    let forward = shot.target.normalize().as_vec3();
    stage.target = stage.eye + forward;
    stage.frame = 0;
    let side = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    let on_ground = shot.air > 0.0;
    let lower = if on_ground { forward.y * 14.0 + 0.8 } else { 4.4 };
    let ball = stage.eye + forward * 14.0 + side * 8.0 - Vec3::Y * lower;
    stage
        .renderer
        .guide(InstanceId(0), Some(Affine3A::from_translation(ball)));
    let floor = Affine3A::from_translation(stage.eye - Vec3::Y * 1.8);
    stage.renderer.guide(InstanceId(1), on_ground.then_some(floor));
    for _ in 0..4 {
        stage.draw(None)?;
    }
    Ok(())
}

pub fn pictures<B: Backend>(stage: &mut Stage<B>, name: &str) -> Result<Vec<Vec<u8>>> {
    prepare(stage)?;
    let globes = system();
    let mut output = Vec::new();
    for shot in shots(&globes) {
        look(stage, &globes, &shot)?;
        output.push(stage.picture(&format!("planet-{}-{name}", shot.name))?);
    }
    Ok(output)
}

pub fn run<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    prepare(stage)?;
    let globes = system();
    for shot in shots(&globes) {
        look(stage, &globes, &shot)?;
        stage.picture(shot.name)?;
        if asked("--measure") {
            let mut timing = super::Timing::default();
            (0..200).try_for_each(|_| stage.draw(Some(&mut timing)))?;
            timing.report(shot.name);
        }
        let Some(index) = shot.measured else { continue };
        let angle = globes[index].angle(shot.eye);
        let scale = f64::from(SIZE[1]) * 0.5 / (FIELD * 0.5).tan();
        let expected = angle.tan() * scale * 2.0;
        let mut shining = globes.clone();
        shining[index].glow = Vec3::splat(2.0);
        stage.renderer.set_space(Some(&Space {
            globes: shining,
            star: SUN,
            air: 0.0,
        }))?;
        let found = wide(&stage.picture("size")?);
        println!(
            "{}: {expected:.1} pixels wide by f64, {found:.1} in the picture",
            shot.name
        );
        if (found - expected).abs() > EDGE + expected * MOST_ERROR {
            return Err(Error::new("space.size", "a globe has a wrong size"));
        }
    }
    Ok(())
}
