mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use support::{FIELD, SIZE, Stage, Timing, ball, colored, floor, single};
use thrust_asset::{Carving, Mesh, Vertex, carve, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result, parallel};
use thrust_render::{
    Detail, DetailDesc, DetailHost, DetailView, Instance, InstanceId, MeshId, Motion, SceneDesc, SceneRoom,
    Visibility,
};

const STONES: usize = 232;
const SIDE: u32 = 600;
const ROW: usize = 16;
const SPACING: f32 = 4.0;
const STEPS: usize = 1500;
const FRAME: f32 = 1000.0 / 60.0;
const DETAIL: DetailDesc = DetailDesc {
    pixels: 1.0,
    triangles: 4_000_000,
    threads: 4,
    per_frame: 48,
};

fn mix(seed: u32, x: i32, y: i32, z: i32) -> f32 {
    let mut word = seed ^ (x as u32).wrapping_mul(0x9E37_79B1);
    word = (word ^ (y as u32).wrapping_mul(0x85EB_CA77)).rotate_left(13);
    word = (word ^ (z as u32).wrapping_mul(0xC2B2_AE3D)).wrapping_mul(0x27D4_EB2F);
    word ^= word >> 15;
    word = word.wrapping_mul(0x2C1B_3C6D);
    (word ^ (word >> 12)) as f32 / u32::MAX as f32
}

fn noise(seed: u32, at: Vec3) -> f32 {
    let cell = at.floor();
    let part = at - cell;
    let part = part * part * (Vec3::splat(3.0) - 2.0 * part);
    let [x, y, z] = [cell.x, cell.y, cell.z].map(|side| side as i32);
    let edge = |y, z| {
        let from = mix(seed, x, y, z);
        from + (mix(seed, x + 1, y, z) - from) * part.x
    };
    let face = |z| {
        let from = edge(y, z);
        from + (edge(y + 1, z) - from) * part.y
    };
    let from = face(z);
    from + (face(z + 1) - from) * part.z
}

fn surface(seed: u32, way: Vec3) -> Vec3 {
    let mut away = 0.75;
    let (mut size, mut step) = (0.42, 1.7);
    for octave in 0..8 {
        let ridge = 1.0 - (noise(seed.wrapping_mul(31).wrapping_add(octave), way * step) * 2.0 - 1.0).abs();
        away += size * (ridge - 0.5);
        size *= 0.4;
        step *= 2.3;
    }
    way * away * vec3(1.0, 1.4, 1.0)
}

fn stone(seed: u32) -> Mesh {
    let mut mesh = Mesh::default();
    let row = SIDE + 1;
    for face in 0..6 {
        let start = mesh.vertices.len() as u32;
        for y in 0..row {
            for x in 0..row {
                let [u, v] = [x, y].map(|at| (at as f32 * 2.0 - SIDE as f32) / SIDE as f32);
                let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
                let cube = match face / 2 {
                    0 => [sign, u, v * sign],
                    1 => [v * sign, sign, u],
                    _ => [u, v * sign, sign],
                };
                let way = (Vec3::from(cube).normalize() * 65536.0).round() / 65536.0;
                mesh.vertices.push(Vertex {
                    position: surface(seed, way).to_array(),
                    ..Vertex::default()
                });
            }
        }
        for index in 0..SIDE * SIDE {
            let at = start + index / SIDE * row + index % SIDE;
            let corners = [at, at + 1, at + row + 1, at, at + row + 1, at + row];
            mesh.indices.extend(corners);
        }
    }
    let mut normals = vec![Vec3::ZERO; mesh.vertices.len()];
    for corners in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = corners.map(|corner| Vec3::from(mesh.vertices[corner as usize].position));
        let normal = (b - a).cross(c - a);
        for corner in corners {
            normals[*corner as usize] += normal;
        }
    }
    for (vertex, normal) in mesh.vertices.iter_mut().zip(normals) {
        let outward = normal.dot(Vec3::from(vertex.position)) >= 0.0;
        let normal = if outward { normal } else { -normal };
        vertex.normal = encode_normal(normal.normalize_or_zero().to_array());
    }
    mesh
}

fn prepare(folder: &Path, count: usize) -> Result<Vec<PathBuf>> {
    let paths: Vec<PathBuf> = (0..count)
        .map(|index| folder.join(format!("stone-{index}.bin")))
        .collect();
    let seeds: Vec<usize> = (0..count).filter(|index| !paths[*index].exists()).collect();
    let start = Instant::now();
    for some in seeds.chunks(6) {
        parallel::map(some, |index| {
            let bytes = carve(stone(*index as u32))?;
            let partial = paths[*index].with_extension("part");
            std::fs::write(&partial, bytes).map_err(Error::wrap("stones.write", partial.display()))?;
            std::fs::rename(&partial, &paths[*index]).map_err(Error::wrap("stones.write", partial.display()))
        })?;
        if some[0] % 24 == 0 {
            println!(
                "stone {} of {count}, {:.0} s",
                some[0],
                start.elapsed().as_secs_f32()
            );
        }
    }
    Ok(paths)
}

struct Host {
    stage: Stage,
    places: Vec<Affine3A>,
}

struct Kept {
    mesh: usize,
    instance: Option<usize>,
}

fn still(mesh: usize, transform: Affine3A) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

impl DetailHost for Host {
    type Kept = Kept;

    fn prepare(&mut self, _: usize, patch: &Mesh) -> Result<Option<Kept>> {
        let Stage { gpu, renderer, .. } = &mut self.stage;
        match renderer.add_mesh(gpu, &single(1, patch.clone())) {
            Ok(mesh) => Ok(Some(Kept {
                mesh: mesh.0,
                instance: None,
            })),
            Err(error) if error.code == "gpu.pool_busy" => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn show(&mut self, object: usize, kept: &mut Kept, shown: bool) -> Result<()> {
        let renderer = &mut self.stage.renderer;
        if let Some(instance) = kept.instance.take() {
            renderer.remove_instance(InstanceId(instance))?;
        }
        if shown {
            kept.instance = Some((renderer.add_instance(&still(kept.mesh, self.places[object]))?).0);
        }
        Ok(())
    }

    fn release(&mut self, _: usize, kept: Kept) -> Result<()> {
        let Stage { gpu, renderer, .. } = &mut self.stage;
        renderer.remove_mesh(gpu, MeshId(kept.mesh))
    }
}

fn scene() -> SceneDesc {
    SceneDesc {
        materials: vec![
            colored([0.2, 0.22, 0.19], 0.95),
            colored([0.45, 0.42, 0.37], 0.85),
        ],
        meshes: vec![floor(0, 200.0), single(1, ball(4, 1.0))],
        instances: vec![
            still(0, Affine3A::IDENTITY),
            still(1, Affine3A::from_translation(Vec3::Y * -500.0)),
        ],
        room: SceneRoom {
            instances: 6000,
            meshes: 6000,
            parts: 6000,
            materials: 0,
            lamps: 0,
            decals: 0,
            megabytes: 640,
            upload_megabytes: 8,
        },
        ..SceneDesc::default()
    }
}

fn view(stage: &Stage) -> DetailView {
    DetailView {
        eye: stage.eye,
        forward: (stage.target - stage.eye).normalize(),
        half_angle: DetailView::half_angle(FIELD, SIZE),
        pixels_per_radian: DetailView::pixels_per_radian(FIELD, SIZE),
    }
}

fn settle(detail: &mut Detail<Host>, host: &mut Host, name: &str) -> Result<()> {
    let start = Instant::now();
    let mut frames = 0;
    while !detail.is_settled() || frames < 60 {
        let view = view(&host.stage);
        detail.follow(&view, host)?;
        host.stage.draw(None)?;
        frames += 1;
        if frames > 3000 {
            return Err(Error::new("stones.settle", "the detail never arrives"));
        }
    }
    println!(
        "{name}: {frames} frames, {:.1} s, {:?}",
        start.elapsed().as_secs_f32(),
        detail.stats()
    );
    host.stage.picture(name).map(|_| ())
}

fn fly(detail: &mut Detail<Host>, host: &mut Host, long: f32) -> Result<()> {
    let mut timing = Timing::default();
    let (mut frames, mut follows) = (Vec::with_capacity(STEPS), Vec::with_capacity(STEPS));
    let reserved = host.stage.gpu.reserved_memory();
    let (mut most, mut unsettled) = (0, 0);
    for step in 0..STEPS {
        let along = step as f32 / STEPS as f32;
        let at = |along: f32| {
            let side = (along * 14.0).sin() * SPACING * 2.5;
            vec3(side, 1.5 + (along * 9.0).sin().abs() * 1.5, (along - 0.5) * long)
        };
        host.stage.eye = at(along);
        host.stage.target = at(along + 0.03) - Vec3::Y * 0.4;
        let start = Instant::now();
        let view = view(&host.stage);
        detail.follow(&view, host)?;
        follows.push(start.elapsed().as_secs_f32() * 1000.0);
        host.stage.draw(Some(&mut timing))?;
        frames.push(start.elapsed().as_secs_f32() * 1000.0);
        most = most.max(detail.stats().resident_triangles);
        unsettled += usize::from(!detail.is_settled());
    }
    for (what, times) in [("follow", &mut follows), ("frame", &mut frames)] {
        times.sort_unstable_by(f32::total_cmp);
        let part = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
        println!(
            "{what}: {:.2} ms in the middle, {:.2} ms 99 %, {:.2} ms at most",
            part(0.5),
            part(0.99),
            part(1.0)
        );
    }
    let late = frames.iter().filter(|frame| **frame > FRAME).count();
    println!("{late} late frames of {STEPS}, {unsettled} with less detail than wanted");
    println!(
        "{most} triangles in memory at most, pool {:?} MB",
        host.stage.gpu.pool_bytes().map(|bytes| bytes >> 20)
    );
    println!("reserved {} MB", host.stage.gpu.reserved_memory() >> 20);
    timing.report(&["pool_copy", "pool_build", "tlas", "gbuffer"]);
    if host.stage.gpu.reserved_memory() != reserved || most > DETAIL.triangles {
        return Err(Error::new("stones.memory", "memory grows"));
    }
    Ok(())
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().collect();
    let has = |wanted: &str| arguments.iter().any(|argument| argument == wanted);
    let count = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("--stones=")?.parse().ok());
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/stones");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("stones.cache", folder.display()))?;
    let paths = prepare(&folder, count.unwrap_or(STONES))?;
    if has("--prepare") {
        return Ok(());
    }
    let mut stage = Stage::new("stones")?;
    stage.load(&scene())?;
    let mut detail = Detail::new(DETAIL)?;
    let mut host = Host {
        stage,
        places: Vec::with_capacity(paths.len()),
    };
    let rows = paths.len().div_ceil(ROW);
    let long = rows as f32 * SPACING;
    let mut triangles = 0;
    for (index, path) in paths.iter().enumerate() {
        let carving = Arc::new(Carving::open(path)?);
        triangles += carving.triangles();
        let [x, z] = [index % ROW, index / ROW].map(|side| (side as f32 + 0.5) * SPACING);
        let place = vec3(x - ROW as f32 * SPACING / 2.0, 1.0, z - long / 2.0);
        let transform = Affine3A::from_rotation_translation(Quat::from_rotation_y(index as f32), place);
        host.places.push(transform);
        detail.add(carving, transform);
    }
    println!("{} stones with {triangles} triangles", paths.len());
    if !has("--measure") {
        let views = [
            (vec3(-34.0, 9.0, -long * 0.6), vec3(0.0, 0.0, 0.0)),
            (vec3(0.0, 1.6, -long * 0.25), vec3(2.0, 1.0, 0.0)),
            (vec3(1.0, 1.4, 0.2), vec3(2.0, 1.1, 2.0)),
        ];
        for (index, (eye, target)) in views.into_iter().enumerate() {
            (host.stage.eye, host.stage.target) = (eye, target);
            settle(&mut detail, &mut host, &format!("view-{index}"))?;
        }
    }
    (host.stage.eye, host.stage.target) = (vec3(0.0, 1.5, -long * 0.5), Vec3::Y);
    settle(&mut detail, &mut host, "start")?;
    fly(&mut detail, &mut host, long)?;
    detail.clear(&mut host)?;
    host.stage.finish()
}
