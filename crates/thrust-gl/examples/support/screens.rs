use super::scene::{ball, block, placed};
use super::{SIZE, Stage, Timing, asked, difference};
use std::sync::atomic::{AtomicUsize, Ordering};
use thrust_asset::{Mesh, save_png};
use thrust_core::math::{Affine3A, Mat3, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_raster::{
    Backend, Board, Effects, Film, InstanceId, Material, MaterialId, Motion, Quality, SceneDesc, SceneHost,
    SceneMesh,
};

const CLOSE: f32 = 1.5;
const BEHIND: f32 = 6.0;

fn scene() -> SceneDesc {
    let mut ground = Mesh::default();
    block(&mut ground, vec3(-30.0, -1.0, -30.0), vec3(30.0, 0.0, 30.0), 1.0);
    let single = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let color = |color| Material {
        color,
        ..Material::default()
    };
    SceneDesc {
        materials: vec![color([0.3, 0.45, 0.25]), color([0.8, 0.1, 0.05])],
        meshes: vec![single(MaterialId(0), ground), single(MaterialId(1), ball(32))],
        instances: vec![
            placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still),
            placed(1, vec3(-2.2, 0.8, 0.0), 0.0, 0.8, Motion::Guided),
        ],
        ..SceneDesc::default()
    }
}

fn film() -> Film {
    let eye = vec3(-2.6, 2.6, 4.5);
    Film {
        eye,
        forward: (vec3(-1.6, 0.8, 0.0) - eye).normalize(),
        up: Vec3::Y,
        vertical_fov: 0.8,
        size: SIZE,
    }
}

fn screen() -> Board {
    Board {
        transform: Affine3A::from_rotation_translation(Quat::from_rotation_y(-0.3), vec3(1.6, 1.4, 0.0)),
        size: [3.2, 1.8],
        opacity: 1.0,
    }
}

fn settled<B: Backend>(stage: &mut Stage<B>, name: &str) -> Result<Vec<u8>> {
    stage.frame = 0;
    for _ in 0..12 {
        stage.draw(None)?;
    }
    let pixels = stage.renderer.read_picture()?;
    save_png(&stage.folder.join(format!("{name}.png")), SIZE, &pixels)?;
    Ok(pixels)
}

fn check<B: Backend>(stage: &mut Stage<B>, allocations: &AtomicUsize) -> Result<()> {
    let film = film();
    stage.renderer.set_effects(Effects {
        vignette: 0.0,
        ..Effects::default()
    });
    (stage.eye, stage.target) = (film.eye, film.eye + film.forward);
    stage.fov = Some(film.vertical_fov);
    let direct = settled(stage, "direct")?;
    let away = 0.5 / (film.vertical_fov * 0.5).tan();
    let head = film.eye - film.forward * BEHIND;
    let right = film.forward.cross(Vec3::Y).normalize();
    let facing = Mat3::from_cols(right, right.cross(film.forward), -film.forward);
    let middle = head + film.forward * away;
    let face_to_face = Board {
        transform: Affine3A::from_mat3_translation(facing, middle),
        size: [SIZE[0] as f32 / SIZE[1] as f32, 1.0],
        opacity: 1.0,
    };
    stage.renderer.film_board(0, Some(&film))?;
    stage.renderer.place_board(0, Some(face_to_face))?;
    (stage.eye, stage.target) = (head, middle);
    let shown = settled(stage, "filmed")?;
    let apart = difference(&direct, &shown);
    println!("camera on a board against the camera itself: {apart:.3}");
    if apart > CLOSE {
        return Err(Error::new("screens.picture", "the board shows something else"));
    }
    let mut blurring = [Vec::new(), Vec::new()];
    stage.renderer.change_quality(Quality {
        motion_blur: 8,
        ..Quality::desktop()
    })?;
    stage.load(&scene())?;
    stage.renderer.film_board(0, Some(&film))?;
    stage.renderer.place_board(0, Some(face_to_face))?;
    for (motion_blur, output) in [0.0, 0.5].into_iter().zip(&mut blurring) {
        stage.renderer.set_effects(Effects {
            vignette: 0.0,
            motion_blur,
            ..Effects::default()
        });
        stage.frame = 0;
        for step in 0..12 {
            let place = vec3(-2.2 + step as f32 * 0.001, 0.8, 0.0);
            let ball = Affine3A::from_scale_rotation_translation(Vec3::splat(0.8), Quat::IDENTITY, place);
            stage.renderer.guide(InstanceId(1), Some(ball));
            stage.draw(None)?;
        }
        *output = stage.renderer.read_picture()?;
    }
    let apart = difference(&blurring[0], &blurring[1]);
    println!("a moving thing on a board with motion blur against without: {apart:.3}");
    if apart > CLOSE {
        return Err(Error::new(
            "screens.moving",
            "moving things are see-through on boards",
        ));
    }
    stage.renderer.guide(InstanceId(1), None);
    room(stage)?;
    settled(stage, "room")?;
    let mut before = 0;
    for frame in 0..160 {
        if frame == 40 {
            before = allocations.load(Ordering::Relaxed);
        }
        let turned = Quat::from_rotation_y(frame as f32 * 0.01) * film.forward;
        let moved = Film {
            forward: turned,
            ..film
        };
        stage.renderer.film_board(0, Some(&moved))?;
        stage.draw(None)?;
    }
    let made = allocations.load(Ordering::Relaxed) - before;
    println!("heap allocations in 120 frames: {made}");
    if made > 0 || stage.renderer.problems()? > 0 {
        return Err(Error::new(
            "screens.frame",
            "frames allocate or the driver reported problems",
        ));
    }
    Ok(())
}

fn room<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    stage.fov = None;
    (stage.eye, stage.target) = (vec3(0.0, 1.8, 6.5), vec3(0.0, 1.1, 0.0));
    stage.renderer.place_board(0, Some(screen()))
}

fn measure<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    room(stage)?;
    for (name, size) in [
        ("no camera", None),
        ("512 x 288", Some([512, 288])),
        ("1280 x 720", Some(SIZE)),
    ] {
        let film = size.map(|size| Film { size, ..film() });
        stage.renderer.film_board(0, film.as_ref())?;
        stage.renderer.place_board(0, film.map(|_| screen()))?;
        let mut timing = Timing::default();
        for frame in 0..90 {
            stage.draw((frame > 10).then_some(&mut timing))?;
        }
        timing.report(name);
    }
    Ok(())
}

pub fn run<B: Backend>(stage: &mut Stage<B>, allocations: &AtomicUsize) -> Result<()> {
    println!("{}", stage.renderer.device_name()?);
    stage.load(&scene())?;
    stage.environment.hour = 10.0;
    if asked("--measure") {
        measure(stage)?;
    } else {
        check(stage, allocations)?;
    }
    stage.finish()
}
