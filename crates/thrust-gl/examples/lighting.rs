mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use support::scene::{ball, block, placed};
use support::{SIZE, Stage, Timing, asked, cache, difference};
use thrust_asset::{Backdrop, Mesh, save_png};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{Effects, Material, MaterialFlags, Motion, OpenGl, Quality, SceneDesc, SceneMesh};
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

const FOLLOWER: usize = 1;
const ROUNDS: u32 = 10;
const BLOCK: u32 = 16;
const SKIPPED: u32 = 5;
const LEAST_CHANGE: f32 = 0.05;

fn quality() -> Quality {
    Quality {
        occlusion: true,
        soft_shadows: true,
        shafts: 12,
        motion_blur: 10,
        ..Quality::desktop()
    }
}

fn materials(skin: bool) -> Vec<Material> {
    let color = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    vec![
        color([0.45, 0.43, 0.4], 0.9),
        color([0.8, 0.12, 0.05], 0.5),
        Material {
            metal: 1.0,
            ..color([0.95; 3], 0.05)
        },
        Material {
            scatter: 0.016,
            flags: if skin {
                MaterialFlags::SKIN
            } else {
                MaterialFlags::default()
            },
            ..color([0.85, 0.55, 0.42], 0.5)
        },
    ]
}

fn scene(skin: bool) -> SceneDesc {
    let mut stones = Mesh::default();
    block(&mut stones, vec3(-60.0, -1.0, -60.0), vec3(60.0, 0.0, 60.0), 1.0);
    for index in 0..7 {
        let x = index as f32 * 1.6 - 4.8;
        block(
            &mut stones,
            vec3(x - 0.3, 0.0, -5.0),
            vec3(x + 0.3, 4.5, -4.4),
            1.0,
        );
    }
    block(&mut stones, vec3(-5.4, 4.5, -5.2), vec3(5.4, 5.0, -4.2), 1.0);
    for step in 0..4 {
        let low = step as f32 * 0.3;
        block(
            &mut stones,
            vec3(-3.4, low, -1.6 - low),
            vec3(-1.6, low + 0.3, -3.4),
            1.0,
        );
    }
    let single = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let still = |mesh, place, size| placed(mesh, place, 0.0, size, Motion::Still);
    SceneDesc {
        materials: materials(skin),
        meshes: vec![
            single(0, stones),
            single(1, ball(32)),
            single(2, ball(48)),
            single(3, ball(48)),
        ],
        instances: vec![
            still(0, Vec3::ZERO, 1.0),
            placed(1, vec3(0.0, 0.5, 0.0), 0.0, 0.5, Motion::Guided),
            still(2, vec3(1.6, 0.8, -1.6), 0.8),
            still(3, vec3(3.4, 0.8, -1.2), 0.8),
        ],
        ..SceneDesc::default()
    }
}

fn panorama(sun: Vec3) -> Vec<Vec3> {
    let (width, height) = (1024, 512);
    let texel = |index: usize| {
        let turn =
            ((index % width) as f32 + 0.5) / width as f32 * std::f32::consts::TAU - std::f32::consts::PI;
        let rise = (0.5 - ((index / width) as f32 + 0.5) / height as f32) * std::f32::consts::PI;
        let way = vec3(turn.sin() * rise.cos(), rise.sin(), -turn.cos() * rise.cos());
        let sky = vec3(0.9, 0.5, 0.35).lerp(vec3(0.12, 0.22, 0.5), rise.max(0.0).sin().powf(0.6));
        let ridge = 0.12 + 0.05 * (turn * 5.0).sin() + 0.03 * (turn * 13.0).sin();
        let base = if rise < 0.0 {
            vec3(0.1, 0.12, 0.06)
        } else if rise < ridge {
            vec3(0.08, 0.07, 0.12)
        } else {
            sky
        };
        let near = way.dot(sun);
        let glow = if rise > ridge { near.max(0.0).powi(64) } else { 0.0 };
        base + vec3(1.0, 0.7, 0.4) * glow * 2.0 + Vec3::splat(if near > 0.9998 { 9000.0 } else { 0.0 })
    };
    (0..width * height).map(texel).collect()
}

fn walk(stage: &mut Stage<OpenGl>, speed: f32, timing: Option<&mut Timing>) -> Result<()> {
    let along = vec3(stage.frame as f32 * speed, 0.0, 0.0);
    let start = stage.eye;
    let target = stage.target;
    (stage.eye, stage.target) = (start + along, target + along);
    let place = vec3(-0.4, 0.5, 0.4) + along;
    let follower = Affine3A::from_scale_rotation_translation(Vec3::splat(0.5), Default::default(), place);
    stage.renderer.guide(FOLLOWER, Some(follower));
    let result = stage.draw(timing);
    (stage.eye, stage.target) = (start, target);
    result
}

fn show(stage: &mut Stage<OpenGl>, name: &str, effects: Effects, speed: f32) -> Result<Vec<u8>> {
    stage.renderer.set_effects(effects);
    stage.frame = 0;
    for _ in 0..4 {
        walk(stage, speed, None)?;
    }
    let pixels = stage.renderer.read_picture()?;
    save_png(&stage.folder.join(format!("{name}.png")), SIZE, &pixels)?;
    Ok(pixels)
}

fn cases() -> [(&'static str, Effects); 5] {
    let plain = Effects::default();
    [
        (
            "occlusion",
            Effects {
                occlusion: 1.0,
                ..plain
            },
        ),
        (
            "soft-shadows",
            Effects {
                sun_radius: 0.05,
                ..plain
            },
        ),
        ("shafts", Effects { shafts: 0.7, ..plain }),
        (
            "motion-blur",
            Effects {
                motion_blur: 0.5,
                ..plain
            },
        ),
        (
            "grade",
            Effects {
                contrast: 1.2,
                saturation: 1.4,
                warmth: 0.6,
                exposure: 1.2,
                ..plain
            },
        ),
    ]
}

fn compare(name: &str, before: &[u8], after: &[u8]) -> Result<()> {
    let change = difference(before, after);
    println!("{name}: mean difference {change:.3}");
    if change < LEAST_CHANGE {
        return Err(Error::new("lighting.picture", format!("{name} changes nothing")));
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-lighting")?, context, Quality::desktop())?;
    println!("{}", stage.renderer.device_name()?);
    (stage.eye, stage.target) = (vec3(0.4, 2.0, 5.6), vec3(0.2, 1.4, -2.0));
    stage.environment.hour = 9.6;
    stage.environment.cloud_cover = 0.2;
    stage.load(&scene(false))?;
    let plain = Effects::default();
    let bare = show(&mut stage, "bare", plain, 0.0)?;
    stage.renderer.change_quality(quality())?;
    stage.load(&scene(false))?;
    let off = show(&mut stage, "off", plain, 0.0)?;
    println!("compiled in but off: {:.3}", difference(&bare, &off));
    if bare != off {
        return Err(Error::new(
            "lighting.off",
            "effects that are off change the picture",
        ));
    }
    if asked("--measure") {
        measure(&mut stage)?;
        return stage.finish();
    }
    for (name, effects) in cases() {
        let speed = if effects.motion_blur > 0.0 { 0.08 } else { 0.0 };
        let without = if speed > 0.0 {
            show(&mut stage, "moving", plain, speed)?
        } else {
            off.clone()
        };
        compare(name, &without, &show(&mut stage, name, effects, speed)?)?;
    }
    stage.load(&scene(true))?;
    let skin = show(&mut stage, "skin", plain, 0.0)?;
    compare("subsurface", &off, &skin)?;
    stage.environment.hour = 12.0;
    let sun = vec3(0.45, 0.3, -0.8).normalize();
    let backdrop = Backdrop::from_panorama([1024, 512], panorama(sun))?;
    stage.renderer.set_backdrop(Some(&backdrop))?;
    let shown = show(&mut stage, "backdrop", plain, 0.0)?;
    compare("backdrop", &skin, &shown)?;
    stage.renderer.turn_backdrop(2.0, 0.7);
    compare(
        "turned backdrop",
        &shown,
        &show(&mut stage, "turned", plain, 0.0)?,
    )?;
    let shadowed = Effects {
        occlusion: 1.0,
        ..plain
    };
    stage.renderer.turn_backdrop(0.0, 1.0);
    let contacts = show(&mut stage, "backdrop-occlusion", shadowed, 0.0)?;
    compare("occlusion in the shade", &shown, &contacts)?;
    let every = Effects {
        occlusion: 1.0,
        sun_radius: 0.03,
        shafts: 0.5,
        motion_blur: 0.4,
        ..plain
    };
    show(&mut stage, "every", every, 0.02)?;
    stage.frame = 0;
    let mut count = 0;
    for frame in 0..240 {
        if frame == 40 {
            count = ALLOCATIONS.load(Ordering::Relaxed);
        }
        walk(&mut stage, 0.02, None)?;
    }
    let count = ALLOCATIONS.load(Ordering::Relaxed) - count;
    println!("heap allocations in 200 frames: {count}");
    if count > 0 {
        return Err(Error::new("lighting.memory", "frames allocate"));
    }
    stage.renderer.set_backdrop(None)?;
    stage.environment.hour = 9.6;
    stage.load(&scene(false))?;
    let again = show(&mut stage, "again", plain, 0.0)?;
    println!("everything taken off again: {:.3}", difference(&bare, &again));
    stage.finish()
}

fn measure(stage: &mut Stage<OpenGl>) -> Result<()> {
    let plain = Effects::default();
    let every = Effects {
        occlusion: 1.0,
        sun_radius: 0.05,
        shafts: 0.7,
        motion_blur: 0.5,
        contrast: 1.2,
        ..plain
    };
    let mut runs: Vec<_> = [("off", plain)]
        .into_iter()
        .chain(cases())
        .chain([("every effect", every)])
        .map(|(name, effects)| (name, effects, Timing::default()))
        .collect();
    for _ in 0..ROUNDS {
        for (_, effects, timing) in &mut runs {
            stage.renderer.set_effects(*effects);
            for frame in 0..BLOCK {
                walk(stage, 0.002, (frame >= SKIPPED).then_some(&mut *timing))?;
            }
        }
        stage.frame = 0;
    }
    for (name, _, timing) in &mut runs {
        timing.report(name);
    }
    Ok(())
}
