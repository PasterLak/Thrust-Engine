#![allow(unsafe_code)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;
use support::{SIZE, Stage, Timing, colored, difference, floor};
use thrust_asset::{Mesh, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Eye, Fov, Pose, Result};
use thrust_gpu::{BufferId, BufferKind};
use thrust_render::{
    Burst, Decal, Eyes, Instance, Material, MaterialFlags, MaterialId, MeshId, Motion, ParticleKind,
    ParticleRoom, SceneDesc, SceneMesh, Settings, View, Visibility,
};

const EYE_DISTANCE: f32 = 0.064;
const FULL_RATE_ANGLE: f32 = 0.4;
const SEARCH: f32 = 60.0;
const LEFT: Fov = Fov {
    left: -1.376,
    right: 1.0,
    up: 0.6,
    down: -0.7364,
};
const TARGETS: [(Vec3, [f32; 3]); 3] = [
    (vec3(-0.5, 1.4, -1.5), [0.9, 0.05, 0.05]),
    (vec3(0.3, 1.7, -4.0), [0.05, 0.9, 0.05]),
    (vec3(3.0, 2.4, -12.0), [0.05, 0.05, 0.9]),
];

static ALLOCATIONS: AtomicU32 = AtomicU32::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn cube(half: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-1.0, 1.0] {
            let normal = axis * side;
            let first = vec3(axis.y, axis.z, axis.x);
            let second = normal.cross(first);
            let corner = |u: f32, v: f32| ((normal + first * u + second * v) * half).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                normal.to_array(),
            );
        }
    }
    mesh
}

fn scene() -> SceneDesc {
    let mut materials = vec![colored([0.4; 3], 0.9), colored([0.6, 0.5, 0.35], 0.4)];
    let mut meshes = vec![
        floor(0, 60.0),
        SceneMesh {
            parts: vec![(MaterialId(1), cube(0.4))],
            flexible: false,
        },
    ];
    let mut instances = Vec::new();
    let mut place = |mesh, position| {
        instances.push(Instance {
            mesh,
            transform: Affine3A::from_translation(position),
            visibility: Visibility::Solid,
            motion: Motion::Still,
        });
    };
    place(MeshId(0), Vec3::ZERO);
    for index in 0..400 {
        let (column, row) = (index % 20, index / 20);
        place(
            MeshId(1),
            vec3(column as f32 * 1.6 - 15.2, 0.4, -14.0 - row as f32 * 1.6),
        );
    }
    for (index, (position, color)) in TARGETS.iter().enumerate() {
        materials.push(Material {
            roughness: 1.0,
            ..colored(*color, 1.0)
        });
        meshes.push(SceneMesh {
            parts: vec![(MaterialId(index + 2), cube(0.02 * -position.z))],
            flexible: false,
        });
        place(MeshId(index + 2), *position);
    }
    let glass = materials.len();
    materials.push(Material {
        flags: MaterialFlags::GLASS,
        ..colored([0.9, 0.95, 0.9], 0.0)
    });
    materials.push(colored([0.7, 0.7, 0.1], 0.6));
    meshes.push(SceneMesh {
        parts: vec![(MaterialId(glass), cube(0.3))],
        flexible: false,
    });
    instances.push(Instance {
        mesh: MeshId(meshes.len() - 1),
        transform: Affine3A::from_rotation_translation(Quat::from_rotation_y(0.5), vec3(1.0, 1.0, -3.0)),
        visibility: Visibility::Shadowless,
        motion: Motion::Still,
    });
    let decals = vec![Decal {
        transform: Affine3A::from_scale_rotation_translation(
            vec3(1.5, 1.5, 0.5),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            vec3(-0.6, 0.0, -4.0),
        ),
        material: MaterialId(glass + 1),
        opacity: 1.0,
    }];
    let particles = ParticleRoom {
        kinds: vec![ParticleKind {
            size: [0.3; 2],
            glow: 3.0,
            gravity: 0.0,
            ..ParticleKind::default()
        }],
        capacity: 256,
    };
    SceneDesc {
        materials,
        meshes,
        instances,
        decals,
        particles,
        ..SceneDesc::default()
    }
}

fn eyes(time: f32) -> [Eye; 2] {
    let position = vec3((time * 0.7).sin() * 0.15, 1.6, 0.0);
    let target = position + vec3((time * 0.5).sin() * 0.05, -0.05, -1.0);
    Eye::pair(Pose::looking(position, target), EYE_DISTANCE, LEFT)
}

fn center_of(pixels: &[u8], channel: usize, near: [f32; 2]) -> [f32; 2] {
    let (mut sum, mut count) = ([0.0f64; 2], 0.0f64);
    for (index, pixel) in pixels.chunks(4).enumerate() {
        let place = [index as u32 % SIZE[0], index as u32 / SIZE[0]];
        if (0..2).any(|side| (place[side] as f32 - near[side] * SIZE[side] as f32).abs() > SEARCH) {
            continue;
        }
        let others = pixel[(channel + 1) % 3].max(pixel[(channel + 2) % 3]);
        if u32::from(pixel[channel]) > u32::from(others) * 2 + 24 {
            let (x, y) = (index % SIZE[0] as usize, index / SIZE[0] as usize);
            sum = [sum[0] + x as f64 + 0.5, sum[1] + y as f64 + 0.5];
            count += 1.0;
        }
    }
    sum.map(|sum| (sum / count.max(1.0)) as f32)
}

struct Theatre {
    stage: Stage,
    buffers: [BufferId; 2],
    keep: bool,
    frame: u32,
    allocations: [u32; 2],
}

impl Theatre {
    fn draw(&mut self, chosen: &[usize], timing: Option<&mut Timing>) -> Result<()> {
        let time = self.frame as f32 / 90.0;
        let both = eyes(time);
        let mut list = both;
        for (place, index) in list.iter_mut().zip(chosen) {
            *place = both[*index];
        }
        let view = Eyes {
            eyes: &list[..chosen.len()],
            time,
            delta: 1.0 / 90.0,
            reset: self.frame == 0,
        };
        let stage = &mut self.stage;
        let start = Instant::now();
        let renderer = &mut stage.renderer;
        let mut commands = renderer.render_eyes(&mut stage.gpu, &view, &stage.environment)?;
        for (index, buffer) in self.buffers.iter().take(chosen.len()).enumerate() {
            if self.keep {
                commands.copy_to_buffer(renderer.eye_screen(index), *buffer)?;
            }
        }
        commands.submit()?;
        self.frame += 1;
        if let Some(timing) = timing {
            timing.add(start.elapsed().as_secs_f32() * 1000.0, &stage.renderer.stats());
        }
        Ok(())
    }

    fn pictures(&mut self, chosen: &[usize]) -> Result<Vec<Vec<u8>>> {
        let bytes = SIZE[0] as usize * SIZE[1] as usize * 4;
        self.frame = 0;
        self.allocations[chosen.len() - 1] = 0;
        for frame in 0..89 {
            if frame == 30 {
                self.stage.renderer.burst(&Burst {
                    count: 40,
                    position: vec3(-1.4, 1.1, -3.0),
                    speed: [0.0; 2],
                    life: [1.0; 2],
                    ..Burst::default()
                })?;
            }
            let before = ALLOCATIONS.load(Ordering::Relaxed);
            self.draw(chosen, None)?;
            if frame >= 60 {
                self.allocations[chosen.len() - 1] += ALLOCATIONS.load(Ordering::Relaxed) - before;
            }
        }
        self.keep = true;
        self.draw(chosen, None)?;
        self.keep = false;
        self.stage.gpu.wait_idle()?;
        let buffers = self.buffers.iter().take(chosen.len());
        let pictures = buffers.map(|buffer| self.stage.gpu.read(*buffer, bytes));
        pictures.collect()
    }

    fn check(&mut self) -> Result<()> {
        let both = self.pictures(&[0, 1])?;
        self.share(false)?;
        let apiece = self.pictures(&[0, 1])?.remove(1);
        self.share(true)?;
        let single = [self.pictures(&[0])?.remove(0), self.pictures(&[1])?.remove(0)];
        self.foveate(Some(FULL_RATE_ANGLE))?;
        let foveated = self.pictures(&[0, 1])?.remove(0);
        self.foveate(None)?;
        let everywhere = vec![true; both[0].len() / 4];
        let same = [0, 1].map(|eye| difference(&both[eye], &single[eye], &everywhere));
        let own = difference(&apiece, &single[1], &everywhere);
        println!("right eye with its own light {own:.3}");
        let again = self.pictures(&[0])?.remove(0);
        let noise = difference(&single[0], &again, &everywhere);
        let apart = difference(&both[0], &both[1], &everywhere);
        println!(
            "mean difference to a single view: left {:.3}, right {:.3}, noise {noise:.3}, between the eyes {apart:.3}",
            same[0], same[1]
        );
        let ([x, y], [width, height]) = (LEFT.center(), LEFT.half());
        let inside: Vec<_> = (0..everywhere.len())
            .map(|index| {
                let (column, row) = (index % SIZE[0] as usize, index / SIZE[0] as usize);
                let across = (column as f32 / SIZE[0] as f32 * 2.0 - 1.0) * width + x;
                let along = (1.0 - row as f32 / SIZE[1] as f32 * 2.0) * height + y;
                across.hypot(along) < FULL_RATE_ANGLE.tan() * 0.9
            })
            .collect();
        let outside: Vec<_> = inside.iter().map(|inside| !inside).collect();
        let foveal = [&inside, &outside].map(|area| {
            [
                difference(&single[0], &foveated, area),
                difference(&single[0], &again, area),
            ]
        });
        println!(
            "foveated lighting: difference in the centre {:.3} (noise {:.3}), outside {:.3} (noise {:.3})",
            foveal[0][0], foveal[0][1], foveal[1][0], foveal[1][1]
        );
        let mut wide = Vec::with_capacity(both[0].len() * 2);
        let row = SIZE[0] as usize * 4;
        for (left, right) in both[0].chunks(row).zip(both[1].chunks(row)) {
            wide.extend_from_slice(left);
            wide.extend_from_slice(right);
        }
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../.cache/stereo/side_by_side.png"
        );
        save_png(path.as_ref(), [SIZE[0] * 2, SIZE[1]], &wide)?;
        let mut worst = 0.0f32;
        let shown = eyes((self.frame - 1) as f32 / 90.0);
        for (channel, (position, _)) in TARGETS.iter().enumerate() {
            let expected = shown.map(|eye| eye.project(*position).unwrap_or_default());
            let found = [0, 1].map(|eye| center_of(&both[eye], channel, expected[eye]));
            let shift = found[0][0] - found[1][0];
            let wanted = (expected[0][0] - expected[1][0]) * SIZE[0] as f32;
            println!(
                "target {} m away: shifted by {shift:.2} pixels, expected {wanted:.2}",
                -position.z
            );
            worst = worst.max((shift - wanted).abs());
            for (found, expected) in found.iter().zip(expected) {
                for side in 0..2 {
                    worst = worst.max((found[side] - expected[side] * SIZE[side] as f32).abs());
                }
            }
        }
        println!("largest error of a place or shift: {worst:.2} pixels");
        println!(
            "heap allocations in 29 steady frames: one eye {}, two eyes {}",
            self.allocations[0], self.allocations[1]
        );
        if self.allocations[1] > self.allocations[0] {
            return Err(Error::new(
                "stereo.memory",
                "the second eye allocates every frame",
            ));
        }
        if same[0].max(same[1]) > noise * 1.2 + 0.02 || worst > 1.5 {
            return Err(Error::new("stereo.eyes", "an eye shows a wrong picture"));
        }
        Ok(())
    }

    fn share(&mut self, shared_light: bool) -> Result<()> {
        let settings = Settings {
            shared_light,
            ..self.stage.renderer.settings()
        };
        self.stage.renderer.apply(&mut self.stage.gpu, settings)
    }

    fn foveate(&mut self, foveation: Option<f32>) -> Result<()> {
        let settings = Settings {
            foveation,
            ..self.stage.renderer.settings()
        };
        self.stage.renderer.apply(&mut self.stage.gpu, settings)
    }

    fn measure(&mut self, label: &str, chosen: &[usize]) -> Result<f32> {
        let mut timing = Timing::default();
        self.frame = 0;
        for frame in 0..240 {
            self.draw(chosen, (frame >= 40).then_some(&mut timing))?;
        }
        println!("{label}");
        timing.report(&[
            "tlas", "sky", "gbuffer", "lighting", "fog", "filter", "upscale", "post",
        ]);
        Ok(timing.total())
    }

    fn monitor(&mut self) -> Result<f32> {
        let mut timing = Timing::default();
        let stage = &mut self.stage;
        for frame in 0..240 {
            let time = frame as f32 / 90.0;
            let eye = eyes(time)[0].pose;
            let view = View {
                eye: eye.position,
                forward: eye.forward(),
                vertical_fov: 2.0 * LEFT.half()[1].atan(),
                time,
                delta: 1.0 / 90.0,
                reset: frame == 0,
                debug: 0,
            };
            let start = Instant::now();
            stage
                .renderer
                .render(&mut stage.gpu, &view, &stage.environment)?
                .submit()?;
            if frame >= 40 {
                timing.add(start.elapsed().as_secs_f32() * 1000.0, &stage.renderer.stats());
            }
        }
        println!("monitor");
        timing.report(&[
            "tlas", "sky", "gbuffer", "lighting", "fog", "filter", "upscale", "post",
        ]);
        Ok(timing.total())
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("stereo")?;
    stage.load(&scene())?;
    let bytes = u64::from(SIZE[0] * SIZE[1] * 4);
    let buffers = [
        stage.gpu.create_buffer(bytes, BufferKind::Readback)?,
        stage.gpu.create_buffer(bytes, BufferKind::Readback)?,
    ];
    let mut theatre = Theatre {
        stage,
        buffers,
        keep: false,
        frame: 0,
        allocations: [0; 2],
    };
    if std::env::args().any(|argument| argument == "--time") {
        theatre.monitor()?;
        let one = theatre.measure("one eye", &[0])?;
        let two = theatre.measure("two eyes", &[0, 1])?;
        theatre.share(false)?;
        let apiece = theatre.measure("two eyes, light for each", &[0, 1])?;
        println!("shared light saves {:.2} ms", apiece - two);
        theatre.share(true)?;
        theatre.foveate(Some(FULL_RATE_ANGLE))?;
        let foveated = theatre.measure("two eyes, foveated lighting", &[0, 1])?;
        println!("foveated lighting saves {:.2} ms", two - foveated);
        println!("two eyes cost {:.2} times one", two / one);
    } else {
        theatre.check()?;
        theatre.monitor()?;
    }
    theatre.stage.finish()
}
