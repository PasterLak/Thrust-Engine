#![allow(unsafe_code)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;
use support::{FIELD, SIZE, Stage, Timing, colored, difference, floor};
use thrust_asset::{Mesh, save_png};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind};
use thrust_render::{
    Canvas, EffectStage, Instance, Lens, Material, MaterialId, MeshId, Motion, Pane, Panes, SceneDesc,
    SceneMesh, ScreenEffect, Visibility,
};

const HALF: [u32; 2] = [SIZE[0] / 2, SIZE[1]];
const MAP: [u32; 2] = [240, 240];
const MONITOR: [u32; 2] = [480, 270];
const SCREEN_MATERIAL: usize = 1;
const TURNED: &str = "vec3 paint(Pixel pixel) {\n    return 1.0 - picture(pixel.uv);\n}";
const HEIGHT: f32 = 24.0;
const RED: Vec3 = vec3(4.0, 0.5, 3.0);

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

struct Show {
    stage: Stage,
    readback: BufferId,
    frame: u32,
}

fn cuboid(half: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-1.0, 1.0] {
            let normal = axis * side;
            let up = if axis == Vec3::Y { Vec3::NEG_Z } else { Vec3::Y };
            let right = up.cross(normal);
            let corner = |u: f32, v: f32| ((normal + right * u + up * v) * half).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                normal.to_array(),
            );
        }
    }
    mesh
}

fn scene() -> SceneDesc {
    let materials = vec![
        colored([0.4, 0.42, 0.38], 0.9),
        Material {
            emissive: 2.0,
            ..colored([1.0; 3], 0.6)
        },
        colored([0.7, 0.03, 0.02], 0.8),
        colored([0.1, 0.25, 0.6], 0.5),
        colored([0.6, 0.5, 0.3], 0.7),
    ];
    let shapes = [
        (1, vec3(3.2, 1.8, 0.1)),
        (2, Vec3::splat(0.5)),
        (3, vec3(0.6, 1.4, 0.6)),
        (4, vec3(1.0, 0.8, 0.5)),
    ];
    let mut meshes = vec![floor(0, 60.0)];
    meshes.extend(shapes.map(|(material, half)| SceneMesh {
        parts: vec![(MaterialId(material), cuboid(half))],
        flexible: false,
    }));
    let mut places = vec![(0, Vec3::ZERO), (1, vec3(0.0, 2.2, -6.0)), (2, RED)];
    for index in 0..24 {
        let angle = index as f32 / 24.0 * std::f32::consts::TAU;
        let mesh = 3 + index % 2;
        let height = [1.4, 0.8][index % 2];
        places.push((mesh, vec3(angle.cos() * 9.0, height, angle.sin() * 9.0)));
    }
    let instances = places.into_iter().map(|(mesh, position)| Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    });
    SceneDesc {
        instances: instances.collect(),
        materials,
        meshes,
        ..SceneDesc::default()
    }
}

fn player(eye: Vec3, target: Vec3, column: u32) -> Pane {
    Pane {
        eye,
        forward: (target - eye).normalize(),
        up: Vec3::Y,
        lens: Lens::Perspective { vertical_fov: FIELD },
        size: HALF,
        corner: Some([column * HALF[0], 0]),
    }
}

fn above(size: [u32; 2], corner: [u32; 2]) -> Pane {
    Pane {
        eye: Vec3::Y * 30.0,
        forward: Vec3::NEG_Y,
        up: Vec3::NEG_Z,
        lens: Lens::Orthographic { height: HEIGHT },
        size,
        corner: Some(corner),
    }
}

impl Show {
    fn draw(
        &mut self,
        panes: &[Pane],
        keep: Option<Option<usize>>,
        timing: Option<&mut Timing>,
    ) -> Result<()> {
        let view = Panes {
            panes,
            time: self.frame as f32 / 60.0,
            delta: 1.0 / 60.0,
            reset: self.frame == 0,
        };
        let start = Instant::now();
        let stage = &mut self.stage;
        let renderer = &mut stage.renderer;
        let mut commands = renderer.render_panes(&mut stage.gpu, &view, &stage.environment)?;
        if let Some(index) = keep {
            let pane = index.and_then(|index| renderer.pane_screen(index));
            commands.copy_to_buffer(pane.unwrap_or(renderer.screen()), self.readback)?;
        }
        commands.submit()?;
        self.frame += 1;
        if let Some(timing) = timing {
            timing.add(start.elapsed().as_secs_f32() * 1000.0, &stage.renderer.stats());
        }
        Ok(())
    }

    fn settle(&mut self, panes: &[Pane], frames: u32) -> Result<()> {
        self.frame = 0;
        (0..frames).try_for_each(|_| self.draw(panes, None, None))
    }

    fn picture(&mut self, panes: &[Pane], pane: Option<usize>, name: &str) -> Result<Vec<u8>> {
        self.draw(panes, Some(pane), None)?;
        self.stage.gpu.wait_idle()?;
        let size = pane.map_or(SIZE, |pane| panes[pane].size);
        let pixels = self
            .stage
            .gpu
            .read(self.readback, (size[0] * size[1] * 4) as usize)?;
        save_png(&self.stage.folder.join(format!("{name}.png")), size, &pixels)?;
        Ok(pixels)
    }
}

fn expect(holds: bool, reason: &'static str) -> Result<()> {
    if holds {
        println!("ok {reason}");
        return Ok(());
    }
    Err(Error::new("panes.example", format!("failed: {reason}")))
}

fn whole(pixels: &[u8]) -> Vec<bool> {
    vec![true; pixels.len() / 4]
}

fn red_center(pixels: &[u8], width: u32) -> [f32; 2] {
    let red = pixels.chunks(4).enumerate().filter(|(_, pixel)| {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(i32::from);
        r > 90 && r > 2 * g && r > 2 * b
    });
    let mut sum = [0.0; 3];
    for (index, _) in red {
        sum[0] += (index as u32 % width) as f32 + 0.5;
        sum[1] += (index as u32 / width) as f32 + 0.5;
        sum[2] += 1.0;
    }
    [sum[0] / sum[2], sum[1] / sum[2]]
}

fn parallel_picture(show: &mut Show) -> Result<()> {
    let alone = [above(SIZE, [0; 2])];
    show.settle(&alone, 90)?;
    let mut timing = Timing::default();
    for _ in 0..60 {
        show.draw(&alone, None, Some(&mut timing))?;
    }
    let quick = show.picture(&alone, None, "above")?;
    show.stage.renderer.trace_paths(true);
    (0..200).try_for_each(|_| show.draw(&alone, None, None))?;
    let exact = show.picture(&alone, None, "above-paths")?;
    show.stage.renderer.trace_paths(false);
    let apart = difference(&quick, &exact, &whole(&quick));
    println!("orthographic: mean difference to the path tracer {apart:.2}");
    timing.report(&["gbuffer", "lighting", "compose"]);
    expect(apart < 2.5, "an orthographic picture matches the path tracer")?;
    let scale = SIZE[1] as f32 / HEIGHT;
    let wanted = [
        SIZE[0] as f32 * 0.5 + RED.x * scale,
        SIZE[1] as f32 * 0.5 + RED.z * scale,
    ];
    let found = red_center(&quick, SIZE[0]);
    println!("red box at {found:?}, expected {wanted:?}");
    let near = (found[0] - wanted[0]).abs() < 1.5 && (found[1] - wanted[1]).abs() < 1.5;
    expect(near, "a map shows a box where its place is, without perspective")
}

fn shared_window(show: &mut Show) -> Result<()> {
    let left = player(vec3(-4.0, 1.7, 7.0), vec3(0.0, 1.8, -6.0), 0);
    let right = player(vec3(6.0, 1.7, -2.0), vec3(-6.0, 1.0, 5.0), 1);
    let watcher = Pane {
        size: MONITOR,
        corner: None,
        ..player(vec3(0.0, 4.0, -5.0), vec3(1.0, 0.0, 6.0), 0)
    };
    show.settle(&[left], 90)?;
    let single = show.picture(&[left], Some(0), "left-alone")?;
    let all = [left, right, above(MAP, [SIZE[0] / 2 - MAP[0] / 2, 16]), watcher];
    show.settle(&all, 90)?;
    let part = show.picture(&all, Some(0), "left")?;
    let apart = difference(&single, &part, &whole(&single));
    println!("a pane beside others differs by {apart:.2}");
    expect(apart < 1.0, "a pane looks the same alone and beside others")?;
    let dark = show.picture(&all, None, "split")?;
    let effect = ScreenEffect::new("turned", EffectStage::Picture, TURNED);
    let turned = show.stage.add_effect(&effect)?;
    show.stage.renderer.set_effect(turned, Some([0.0; 8]))?;
    let mut back = show.picture(&all, None, "split-turned")?;
    show.stage.renderer.set_effect(turned, None)?;
    for value in back
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .flat_map(|pixel| &mut pixel[..3])
    {
        *value = 255 - *value;
    }
    let apart = difference(&dark, &back, &whole(&dark));
    println!("turned panes, turned back, differ by {apart:.2}");
    expect(apart < 1.0, "an effect paints every pane in its own place")?;
    let stage = &mut show.stage;
    stage
        .renderer
        .show_pane(&mut stage.gpu, MaterialId(SCREEN_MATERIAL), Some(3))?;
    (0..90).try_for_each(|_| show.draw(&all, None, None))?;
    let mut timing = Timing::default();
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..8 {
        show.draw(&all, None, None)?;
    }
    let made = ALLOCATIONS.load(Ordering::Relaxed) - before;
    for _ in 0..60 {
        show.draw(&all, None, Some(&mut timing))?;
    }
    let lit = show.picture(&all, None, "split-screen")?;
    println!("four panes");
    timing.report(&["panes", "gbuffer", "lighting", "compose"]);
    expect(made == 0, "no allocation per frame")?;
    let shown = difference(&dark, &lit, &whole(&dark));
    println!("the screen in the scene changes the picture by {shown:.2}");
    expect(shown > 1.0, "a material shows the picture of a pane")?;
    let font = thrust_platform::system_font();
    let font = font.ok_or_else(|| Error::new("panes.font", "no system font"))?;
    let mut menu = Canvas::new(&font, [200, 100])?;
    menu.clear([0x40, 0xc0, 0x20, 0xff]);
    let stage = &mut show.stage;
    stage.renderer.show_overlay(&mut stage.gpu, Some(&menu))?;
    let covered = show.picture(&all, None, "menu")?;
    show.stage.renderer.show_overlay(&mut show.stage.gpu, None)?;
    let middle = ((SIZE[1] / 2 * SIZE[0] + SIZE[0] / 2) * 4) as usize;
    expect(
        covered[middle..middle + 3] == [0x40, 0xc0, 0x20],
        "an overlay lies over all panes",
    )
}

fn main() -> Result<()> {
    let mut stage = Stage::new("panes")?;
    stage.load(&scene())?;
    for _ in 0..90 {
        stage.draw(None)?;
    }
    let first = stage.picture("monitor")?;
    let readback = stage
        .gpu
        .create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?;
    let mut show = Show {
        stage,
        readback,
        frame: 0,
    };
    parallel_picture(&mut show)?;
    shared_window(&mut show)?;
    let mut stage = show.stage;
    let outside = Pane {
        corner: Some([1, 0]),
        ..above(SIZE, [0; 2])
    };
    let view = Panes {
        panes: &[outside],
        time: 0.0,
        delta: 0.0,
        reset: true,
    };
    let refused = stage
        .renderer
        .render_panes(&mut stage.gpu, &view, &stage.environment);
    expect(refused.is_err(), "a pane outside the window is refused")?;
    stage
        .renderer
        .show_pane(&mut stage.gpu, MaterialId(SCREEN_MATERIAL), None)?;
    stage.rewind();
    for _ in 0..90 {
        stage.draw(None)?;
    }
    let again = stage.picture("monitor-again")?;
    let apart = difference(&first, &again, &whole(&first));
    println!("the monitor picture after panes differs by {apart:.2}");
    expect(apart < 1.0, "the simple view works again after panes")?;
    stage.finish()
}
