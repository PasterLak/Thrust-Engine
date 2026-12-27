mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::scene::{ball, block, placed};
use support::{SIZE, Stage, Timing, asked, cache, difference, number};
use thrust_asset::{Mesh, Splat, Splats, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{Material, Motion, OpenGl, Quality, SceneDesc, SceneMesh, SplatPlace};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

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
        unsafe { System.dealloc(pointer, layout) }
    }
}

const SETTLE: Duration = Duration::from_millis(150);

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
        materials: vec![color([0.4, 0.42, 0.38]), color([0.8, 0.12, 0.05])],
        meshes: vec![single(0, ground), single(1, ball(32))],
        instances: vec![
            placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still),
            placed(1, vec3(-1.6, 0.8, 1.2), 0.0, 0.8, Motion::Still),
        ],
        ..SceneDesc::default()
    }
}

fn shell(count: usize) -> impl Iterator<Item = Splat> {
    let size = 0.9 / (count as f32).sqrt();
    (0..count).map(move |index| {
        let height = 1.0 - 2.0 * (index as f32 + 0.5) / count as f32;
        let turn = index as f32 * 2.399_963;
        let around = (1.0 - height * height).sqrt();
        let out = vec3(around * turn.cos(), height, around * turn.sin());
        let wave = 1.0 + 0.12 * (out.x * 9.0).sin() * (out.y * 7.0).cos();
        let stripe = (out.y * 12.0 + out.x * 5.0).sin() * 0.5 + 0.5;
        Splat {
            place: out * 1.4 * wave,
            scale: vec3(size * 3.0, size * 3.0, size * 0.2),
            turn: Quat::from_rotation_arc(Vec3::Z, out),
            color: [0.15 + 0.8 * stripe, 0.55, 0.95 - 0.7 * stripe],
            opacity: 0.95,
        }
    })
}

fn at(place: Vec3) -> SplatPlace {
    SplatPlace {
        transform: Affine3A::from_translation(place),
        opacity: 1.0,
        brightness: 1.0,
    }
}

fn settled(stage: &mut Stage<OpenGl>, name: &str) -> Result<Vec<u8>> {
    stage.frame = 0;
    stage.draw(None)?;
    std::thread::sleep(SETTLE);
    stage.frame = 0;
    stage.draw(None)?;
    let pixels = stage.renderer.read_picture()?;
    save_png(&stage.folder.join(format!("{name}.png")), SIZE, &pixels)?;
    Ok(pixels)
}

fn middle(pixels: &[u8]) -> [u8; 3] {
    let place = ((SIZE[1] / 2 * SIZE[0] + SIZE[0] / 2) * 4) as usize;
    [pixels[place], pixels[place + 1], pixels[place + 2]]
}

fn wall(z: f32, color: [f32; 3]) -> impl Iterator<Item = Splat> {
    let lines = |index: i32| (index - 10) as f32 * 0.05;
    (0..441).map(move |index| Splat {
        place: vec3(lines(index % 21), lines(index / 21), z),
        scale: Vec3::splat(0.05),
        turn: Quat::IDENTITY,
        color,
        opacity: 1.0,
    })
}

fn check(stage: &mut Stage<OpenGl>) -> Result<()> {
    let bare = settled(stage, "bare")?;
    let walls = wall(0.0, [1.0, 0.0, 0.0]).chain(wall(0.4, [0.0, 0.2, 1.0]));
    let walls = stage.renderer.add_splats(&Splats::collect(walls, "walls")?)?;
    let view = stage.view();
    let ahead = view.eye + view.forward * 4.0;
    for (name, turn, wanted) in [
        ("front", 0.0, [0, 51, 255]),
        ("back", std::f32::consts::PI, [255, 0, 0]),
    ] {
        let facing = Quat::from_rotation_arc(Vec3::Z, -view.forward) * Quat::from_rotation_y(turn);
        let place = SplatPlace {
            transform: Affine3A::from_rotation_translation(facing, ahead),
            ..at(Vec3::ZERO)
        };
        stage.renderer.place_splats(walls, Some(place))?;
        let found = middle(&settled(stage, name)?);
        println!("{name}: {found:?}, wanted {wanted:?}");
        if found
            .iter()
            .zip(wanted)
            .any(|(found, wanted)| found.abs_diff(wanted) > 4)
        {
            return Err(Error::new(
                "splats.color",
                "a wrong wall is in front or its color is off",
            ));
        }
    }
    stage.renderer.remove_splats(walls)?;
    let count = number("--count", 200_000usize);
    let cloud = stage
        .renderer
        .add_splats(&Splats::collect(shell(count), "shell")?)?;
    stage
        .renderer
        .place_splats(cloud, Some(at(vec3(1.2, 1.5, 0.0))))?;
    let shown = settled(stage, "cloud")?;
    println!("cloud: mean difference {:.3}", difference(&bare, &shown));
    let mut before = 0;
    for frame in 0..240 {
        if frame == 40 {
            before = ALLOCATIONS.load(Ordering::Relaxed);
        }
        let turned = SplatPlace {
            transform: Affine3A::from_rotation_translation(
                Quat::from_rotation_y(frame as f32 * 0.03),
                vec3(1.2, 1.5, 0.0),
            ),
            ..at(Vec3::ZERO)
        };
        stage.renderer.place_splats(cloud, Some(turned))?;
        stage.draw(None)?;
    }
    let made = ALLOCATIONS.load(Ordering::Relaxed) - before;
    println!("heap allocations in 200 frames: {made}");
    if made > 0 {
        return Err(Error::new("splats.memory", "frames allocate"));
    }
    stage.renderer.remove_splats(cloud)?;
    let again = settled(stage, "again")?;
    println!("taken away again: {:.3}", difference(&bare, &again));
    if stage.renderer.problems()? > 0 {
        return Err(Error::new("splats.gl", "OpenGL reported problems"));
    }
    Ok(())
}

fn measure(stage: &mut Stage<OpenGl>) -> Result<()> {
    let clouds = [0usize, 100_000, 400_000, 1_000_000];
    for count in clouds {
        let id = if count > 0 {
            let begun = Instant::now();
            let id = stage
                .renderer
                .add_splats(&Splats::collect(shell(count), "shell")?)?;
            stage.renderer.place_splats(id, Some(at(vec3(1.2, 1.5, 0.0))))?;
            stage.draw(None)?;
            println!(
                "{count} splats ready in {:.0} ms",
                begun.elapsed().as_secs_f32() * 1e3
            );
            Some(id)
        } else {
            None
        };
        let mut timing = Timing::default();
        for frame in 0..90 {
            stage.draw((frame > 10).then_some(&mut timing))?;
        }
        timing.report(&format!("{count} splats"));
        if let Some(id) = id {
            stage.renderer.remove_splats(id)?;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: !asked("--measure"),
        vertical_sync: false,
    })?;
    let mut stage = Stage::<OpenGl>::new(cache("gl-splats")?, context, Quality::desktop())?;
    println!("{}", stage.renderer.device_name()?);
    stage.load(&scene())?;
    stage.environment.hour = 10.0;
    (stage.eye, stage.target) = (vec3(0.0, 1.8, 6.0), vec3(0.0, 1.2, 0.0));
    let path: String = number("--file", String::new());
    if !path.is_empty() {
        let splats = Splats::load(Path::new(&path))?;
        println!("{} splats", splats.len());
        let id = stage.renderer.add_splats(&splats)?;
        stage.renderer.place_splats(id, Some(at(Vec3::Y)))?;
        settled(&mut stage, "file")?;
        return stage.finish();
    }
    if asked("--measure") {
        measure(&mut stage)?;
    } else {
        check(&mut stage)?;
    }
    stage.finish()
}
