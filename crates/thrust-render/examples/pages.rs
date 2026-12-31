mod support;

use std::path::Path;
use support::{Stage, Timing, difference, floor};
use thrust_asset::{AssetStore, TextureJob, TextureKind, open_pages, save_png};
use thrust_core::math::{Affine3A, DVec2, Vec3, dvec2, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Material, MeshId, Motion, SceneDesc, Settings, Visibility, rolling};

const LARGE: u32 = 8192;
const WHOLE: u32 = 4096;
const SHEETS: usize = 9;
const HALF: f32 = 40.0;
const MEGABYTES: u32 = 32;
const SCARCE: u32 = 4;
const PLAIN: u32 = 1024;
const MOVES: usize = 600;
const QUICK: usize = 90;
const STEADY: usize = 400;

fn name(side: u32, index: usize) -> String {
    format!("sheet-{side}-{index}.png")
}

fn paint(side: u32, index: usize) -> Vec<u8> {
    let hue = Vec3::from([0, 1, 2].map(|part| 0.5 + 0.5 * (index as f32 * 2.1 + part as f32 * 2.0).sin()));
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let at = dvec2(f64::from(x), f64::from(y));
            let wide = rolling(index as u64, at / 512.0) as f32;
            let fine = rolling(index as u64 + 50, at / 6.0) as f32;
            let line = x % 256 < 3 || y % 256 < 3;
            let shade = if line {
                0.05
            } else {
                0.25 + 0.45 * wide + 0.3 * fine
            };
            let color = hue.lerp(Vec3::ONE, wide * 0.5) * shade * 255.0;
            pixels.extend([color.x as u8, color.y as u8, color.z as u8, 255]);
        }
    }
    pixels
}

fn prepare(folder: &Path, side: u32) -> Result<()> {
    let store = AssetStore::folder(folder, folder);
    for index in 0..SHEETS {
        let path = folder.join(name(side, index));
        if !path.exists() {
            println!("painting sheet {index} of {side}");
            save_png(&path, [side; 2], &paint(side, index))?;
        }
        let job = TextureJob {
            path: name(side, index),
            kind: TextureKind::Color,
        };
        open_pages(&job, &store)?;
    }
    Ok(())
}

fn scene(side: u32, megabytes: u32) -> SceneDesc {
    let materials = (0..SHEETS).map(|index| Material {
        albedo: Some(name(side, index)),
        roughness: 0.9,
        ..Material::default()
    });
    let place = |index: usize| {
        let [column, row] = [index % 3, index / 3].map(|side| (side as f32 - 1.0) * HALF * 2.0);
        Instance {
            mesh: MeshId(index),
            transform: Affine3A::from_translation(vec3(column, 0.0, row)),
            visibility: Visibility::Solid,
            motion: Motion::Still,
        }
    };
    SceneDesc {
        materials: materials.collect(),
        meshes: (0..SHEETS).map(|index| floor(index, HALF)).collect(),
        instances: (0..SHEETS).map(place).collect(),
        page_megabytes: megabytes,
        fine_textures: megabytes == 0,
        ..SceneDesc::default()
    }
}

fn look(stage: &mut Stage, view: usize) {
    let [eye, target] = [
        [vec3(-60.0, 1.7, 55.0), vec3(-52.0, 0.0, 47.0)],
        [vec3(3.0, 0.6, 2.0), vec3(2.0, 0.0, 1.2)],
        [vec3(70.0, 14.0, -20.0), vec3(30.0, 0.0, -60.0)],
        [vec3(0.0, 90.0, 60.0), vec3(0.0, 0.0, 0.0)],
    ][view];
    (stage.eye, stage.target) = (eye, target);
}

fn pictures(stage: &mut Stage, kind: &str, least: usize) -> Result<Vec<Vec<u8>>> {
    let mut found = Vec::new();
    for view in 0..4 {
        look(stage, view);
        stage.rewind();
        let mut frames = 0;
        while frames < least || !stage.renderer.textures_settled() && frames < least + 400 {
            stage.draw(None)?;
            frames += 1;
        }
        println!(
            "  view {view}: {frames} frames, {} MB",
            stage.renderer.stats().texture_bytes >> 20
        );
        found.push(stage.picture(&format!("{kind}-{view}"))?);
    }
    Ok(found)
}

fn travel(stage: &mut Stage) -> Result<()> {
    let mut timing = Timing::default();
    let reserved = stage.gpu.reserved_memory();
    for step in 0..MOVES {
        let turn = step as f64 / MOVES as f64 * std::f64::consts::TAU;
        let at = DVec2::from_angle(turn) * 70.0;
        let ahead = DVec2::from_angle(turn + 0.15) * 66.0;
        stage.eye = vec3(at.x as f32, 1.7, at.y as f32);
        stage.target = vec3(ahead.x as f32, 0.6, ahead.y as f32);
        stage.draw(Some(&mut timing))?;
    }
    println!("a drive of 440 m over all sheets in {MOVES} frames");
    let slowest = timing.cpu.iter().copied().fold(0.0, f32::max);
    timing.report(&["pages", "stream", "gbuffer"]);
    println!("  slowest frame on the CPU {slowest:.2} ms");
    if stage.gpu.reserved_memory() != reserved {
        return Err(Error::new("pages.memory", "memory grows"));
    }
    stage.picture("drive").map(|_| ())
}

fn compare(one: &[Vec<u8>], two: &[Vec<u8>], limit: f32) -> Result<()> {
    for (view, (one, two)) in one.iter().zip(two).enumerate() {
        let apart = difference(one, two, &vec![true; one.len() / 4]);
        println!("  view {view}: mean difference {apart:.3} of 255");
        if apart > limit {
            return Err(Error::new(
                "pages.picture",
                "pages look different from whole textures",
            ));
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/pages");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("pages.cache", folder.display()))?;
    prepare(&folder, LARGE)?;
    prepare(&folder, WHOLE)?;
    if std::env::args().any(|argument| argument == "--prepare") {
        return Ok(());
    }
    let mut stage = Stage::new("pages")?;
    let bytes = u64::from(LARGE).pow(2) * 2 / 3 * SHEETS as u64;
    println!("textures of {} MB in {MEGABYTES} MB", bytes >> 20);
    stage.load(&scene(LARGE, MEGABYTES))?;
    pictures(&mut stage, "large", QUICK)?;
    travel(&mut stage)?;
    if std::env::args().any(|argument| argument == "--measure") {
        return stage.finish();
    }
    println!("the same in {SCARCE} MB");
    stage.load(&scene(LARGE, SCARCE))?;
    pictures(&mut stage, "scarce", QUICK)?;
    travel(&mut stage)?;
    let settings = Settings {
        texture_budget: PLAIN,
        ..stage.renderer.settings()
    };
    stage.renderer.apply(&mut stage.gpu, settings)?;
    println!("textures of {WHOLE} in pages and whole");
    stage.load(&scene(WHOLE, MEGABYTES))?;
    let paged = pictures(&mut stage, "paged", STEADY)?;
    stage.load(&scene(WHOLE, 0))?;
    let plain = pictures(&mut stage, "plain", STEADY)?;
    compare(&paged, &plain, 0.8)?;
    stage.finish()
}
