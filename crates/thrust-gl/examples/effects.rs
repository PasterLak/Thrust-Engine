mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use support::scene::{ball, placed};
use support::{Stage, Timing, asked, cache, difference};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Burst, Decal, Impact, Lamp, Material, MaterialFlags, Motion, OpenGl, ParticleKind, ParticleRoom, Quality,
    SceneDesc, SceneMesh, SceneRoom,
};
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

const MOVED: usize = 3;
const SETTLED: usize = 60;
const LEAST_CHANGE: f32 = 0.05;

fn quality() -> Quality {
    Quality {
        lamp_shadows: 12,
        reflections: 128,
        mirror_scale: 0.7,
        ..Quality::desktop()
    }
}

fn wall(color: Material, half: [f32; 2]) -> (Material, SceneMesh) {
    let [x, y] = half;
    let mut mesh = Mesh::default();
    mesh.quad(
        [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        [0.0, 0.0, 1.0],
    );
    (color, single(mesh))
}

fn single(mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(0, mesh)],
        flexible: false,
    }
}

fn scene() -> SceneDesc {
    let color = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let glass = Material {
        flags: MaterialFlags::GLASS,
        ior: 1.5,
        ..color([0.4, 0.8, 0.9], 0.02)
    };
    let steel = Material {
        metal: 1.0,
        ..color([0.9; 3], 0.02)
    };
    let mut parts = vec![
        wall(color([0.5; 3], 0.9), [20.0, 20.0]),
        wall(steel.clone(), [1.5, 1.0]),
        wall(glass, [0.6, 1.0]),
        (color([0.8, 0.2, 0.1], 0.4), single(ball(24))),
        (steel, single(ball(24))),
        (color([0.1, 0.3, 0.9], 0.8), single(ball(4))),
    ];
    for (material, (_, mesh)) in parts.iter_mut().enumerate() {
        mesh.parts[0].0 = material;
    }
    let (materials, meshes) = parts.into_iter().unzip();
    let mut floor = placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still);
    floor.transform = Affine3A::from_quat(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    let still = |mesh, place, size| placed(mesh, place, 0.0, size, Motion::Still);
    SceneDesc {
        materials,
        meshes,
        instances: vec![
            floor,
            still(1, vec3(-1.2, 1.2, -3.0), 1.0),
            still(2, vec3(1.4, 1.0, -0.6), 1.0),
            placed(3, vec3(0.0, 0.8, -1.0), 0.0, 0.3, Motion::Guided),
            still(4, vec3(2.6, 0.7, -1.6), 0.6),
        ],
        lamps: vec![Lamp {
            position: vec3(0.6, 3.2, -0.4),
            radius: 9.0,
            color: Vec3::splat(1.0),
            ..Lamp::default()
        }],
        room: SceneRoom {
            decals: 4,
            ..SceneRoom::default()
        },
        particles: ParticleRoom {
            kinds: vec![ParticleKind {
                color: [vec3(1.0, 0.6, 0.2); 2],
                glow: 8.0,
                impact: Impact::Bounce(0.5),
                ..ParticleKind::default()
            }],
            capacity: 4096,
        },
        ..SceneDesc::default()
    }
}

fn start(stage: &mut Stage<OpenGl>, quality: Quality, painted: bool) -> Result<Option<usize>> {
    stage.renderer.change_quality(quality)?;
    stage.load(&scene())?;
    let decal = Decal {
        transform: Affine3A::from_scale_rotation_translation(
            vec3(0.9, 0.9, 0.4),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            vec3(0.0, 0.0, 0.8),
        ),
        material: 5,
        opacity: 0.9,
    };
    painted.then(|| stage.renderer.add_decal(&decal)).transpose()
}

fn step(stage: &mut Stage<OpenGl>, thrown: bool, timing: Option<&mut Timing>) -> Result<()> {
    let place = vec3((stage.time() * 2.0).sin() * 0.8, 0.8, -1.0);
    let shown = Affine3A::from_scale_rotation_translation(Vec3::splat(0.3), Quat::IDENTITY, place);
    stage.renderer.guide(MOVED, Some(shown));
    if thrown {
        stage.renderer.burst(&Burst {
            count: 8,
            position: vec3(-0.6, 0.3, 0.2),
            spread: 0.4,
            speed: [2.0, 3.0],
            ..Burst::default()
        })?;
    }
    stage.draw(timing)
}

fn show(stage: &mut Stage<OpenGl>, name: &str, quality: Quality, extras: [bool; 2]) -> Result<Vec<u8>> {
    start(stage, quality, extras[0])?;
    for _ in 0..SETTLED {
        step(stage, extras[1], None)?;
    }
    stage.picture(name)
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-effects")?, context, quality())?;
    (stage.eye, stage.target) = (vec3(0.6, 1.7, 3.6), vec3(0.4, 0.9, -1.5));
    stage.environment.hour = 21.5;
    let all = show(&mut stage, "all", quality(), [true; 2])?;
    let without = |change: fn(&mut Quality)| {
        let mut quality = quality();
        change(&mut quality);
        quality
    };
    let cases = [
        ("no-decal", quality(), [false, true]),
        ("no-particles", quality(), [true, false]),
        (
            "no-lamp-shadows",
            without(|quality| quality.lamp_shadows = 0),
            [true; 2],
        ),
        ("no-probe", without(|quality| quality.reflections = 0), [true; 2]),
        (
            "no-mirror",
            without(|quality| quality.mirror_scale = 0.0),
            [true; 2],
        ),
    ];
    for (name, quality, extras) in cases {
        let change = difference(&all, &show(&mut stage, name, quality, extras)?);
        println!("{name}: mean difference {change:.3}");
        if change < LEAST_CHANGE {
            return Err(Error::new("effects.picture", format!("{name} changes nothing")));
        }
    }
    let decal = start(&mut stage, quality(), true)?;
    let mut timing = Timing::default();
    timing.cpu.reserve(1000);
    timing.gpu.reserve(1000);
    timing.whole.reserve(1000);
    let mut count = 0;
    for frame in 0..400 {
        if frame == 100 {
            count = ALLOCATIONS.load(Ordering::Relaxed);
        }
        if let Some(decal) = decal {
            stage
                .renderer
                .set_decal(decal, 0.5 + 0.4 * (frame as f32 * 0.1).sin())?;
        }
        step(&mut stage, true, (frame >= 100).then_some(&mut timing))?;
    }
    let count = ALLOCATIONS.load(Ordering::Relaxed) - count;
    timing.report("every effect at once");
    println!("heap allocations in 300 frames: {count}");
    if count > 0 {
        return Err(Error::new("effects.memory", "frames allocate"));
    }
    stage.finish()
}
