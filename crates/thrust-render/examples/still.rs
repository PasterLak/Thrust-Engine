mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;
use support::{ball, colored, floor, place, single};
use thrust_asset::{AssetStore, Backdrop, Detail, load_model, load_pfm, save_hdr, save_pfm, save_png};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig};
use thrust_render::{
    Environment, Lamp, Material, MaterialFlags, PathSettings, Renderer, RendererConfig, SceneDesc, Settings,
    Still, StillDesc, View,
};

struct Options {
    model: Option<PathBuf>,
    out: PathBuf,
    size: [u32; 2],
    desc: StillDesc,
    backdrop: Option<PathBuf>,
    denoiser: Option<PathBuf>,
    hour: f32,
    eye: Option<Vec3>,
    target: Option<Vec3>,
    field: f32,
    aperture: f32,
    focus: Option<f32>,
    check: bool,
    validation: bool,
    launch: bool,
}

fn wrong(what: impl std::fmt::Display) -> Error {
    Error::new("still.arguments", what)
}

fn parse() -> Result<Options> {
    let mut options = Options {
        model: None,
        out: PathBuf::from(".cache/still.png"),
        size: [1280, 720],
        desc: StillDesc {
            samples: 256,
            ..StillDesc::default()
        },
        backdrop: None,
        denoiser: None,
        hour: 10.0,
        eye: None,
        target: None,
        field: 0.8,
        aperture: 0.0,
        focus: None,
        check: false,
        validation: false,
        launch: false,
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut text = || words.next().ok_or_else(|| wrong(format!("{word} needs a value")));
        let number = |text: String| text.parse::<f32>().map_err(|_| wrong(format!("{word} {text}")));
        let paths = &mut options.desc.paths;
        match word.as_str() {
            "--out" => options.out = text()?.into(),
            "--size" => options.size = [number(text()?)? as u32, number(text()?)? as u32],
            "--samples" => options.desc.samples = number(text()?)? as u32,
            "--noise" => options.desc.noise = Some(number(text()?)? / 100.0),
            "--quick" => *paths = PathSettings::default(),
            "--bounces" => paths.bounces = number(text()?)? as u32,
            "--panes" => paths.panes = number(text()?)? as u32,
            "--brightest" => paths.brightest = number(text()?)?,
            "--denoise" => paths.denoise = number(text()?)?,
            "--first" => paths.first_sample = number(text()?)? as u32,
            "--backdrop" => options.backdrop = Some(text()?.into()),
            "--denoiser" => options.denoiser = Some(text()?.into()),
            "--hour" => options.hour = number(text()?)?,
            "--eye" => options.eye = Some(vec3(number(text()?)?, number(text()?)?, number(text()?)?)),
            "--target" => options.target = Some(vec3(number(text()?)?, number(text()?)?, number(text()?)?)),
            "--fov" => options.field = number(text()?)?.to_radians(),
            "--aperture" => options.aperture = number(text()?)?,
            "--focus" => options.focus = Some(number(text()?)?),
            "--check" => options.check = true,
            "--validation" => options.validation = true,
            "--launch" => options.launch = true,
            _ if !word.starts_with("--") => options.model = Some(word.into()),
            _ => return Err(wrong(format!("unknown option {word}"))),
        }
    }
    Ok(options)
}

fn samples() -> (SceneDesc, [Vec3; 2]) {
    let glass = Material {
        flags: MaterialFlags::GLASS,
        ..colored([0.92, 0.97, 0.95], 0.0)
    };
    let mirror = Material {
        metal: 1.0,
        ..colored([0.95, 0.78, 0.45], 0.08)
    };
    let materials = vec![
        colored([0.55; 3], 0.8),
        glass,
        mirror,
        colored([0.75, 0.12, 0.08], 0.35),
        colored([0.1, 0.3, 0.7], 0.6),
    ];
    let mut meshes = vec![floor(0, 40.0)];
    let mut instances = vec![place(0, Vec3::ZERO)];
    for material in 1..materials.len() {
        meshes.push(single(material, ball(64, 0.0)));
        let across = (material as f32 - 2.5) * 2.4;
        instances.push(place(material, vec3(across, 1.0, 0.0)));
    }
    let scene = SceneDesc {
        materials,
        meshes,
        instances,
        lamps: vec![Lamp {
            position: vec3(0.0, 4.0, 3.0),
            color: vec3(30.0, 22.0, 12.0),
            ..Lamp::default()
        }],
        ..SceneDesc::default()
    };
    (scene, [vec3(0.0, 2.6, 10.0), vec3(0.0, 0.9, 0.0)])
}

fn read_scene(store: &AssetStore, file: &str) -> Result<(SceneDesc, [Vec3; 2])> {
    let model = load_model(store, file, Detail::Full)?;
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for vertex in model.parts.iter().flat_map(|part| &part.mesh.vertices) {
        let place = Vec3::from_array(vertex.position);
        (low, high) = (low.min(place), high.max(place));
    }
    if low.x > high.x {
        return Err(Error::new("still.model", format!("{file} has no meshes")));
    }
    let mut materials: Vec<Material> = model
        .materials
        .into_iter()
        .map(|source| Material {
            color: source.color,
            roughness: source.roughness,
            metal: source.metal,
            emissive: source.emissive.into_iter().fold(0.0, f32::max),
            albedo: source.albedo,
            normal: source.normal,
            arm: source.arm,
            cutout: source.cutout,
            ..Material::default()
        })
        .collect();
    if materials.is_empty() {
        materials.push(colored([0.7; 3], 0.6));
    }
    let ground = materials.len();
    materials.push(colored([0.45; 3], 0.85));
    let size = (high - low).length();
    let mut meshes: Vec<_> = model
        .parts
        .into_iter()
        .map(|part| single(part.material, part.mesh))
        .collect();
    let mut instances: Vec<_> = (0..meshes.len()).map(|mesh| place(mesh, Vec3::ZERO)).collect();
    meshes.push(floor(ground, size * 20.0));
    instances.push(place(meshes.len() - 1, Vec3::Y * low.y));
    let middle = (low + high) * 0.5;
    let scene = SceneDesc {
        materials,
        meshes,
        instances,
        ..SceneDesc::default()
    };
    Ok((scene, [middle + vec3(0.55, 0.35, 1.0) * size * 1.1, middle]))
}

fn locate(model: &Path) -> Result<(PathBuf, String)> {
    let full = std::path::absolute(model).map_err(Error::wrap("still.model", model.display()))?;
    let folder = full.parent();
    let root = folder.and_then(Path::parent);
    let name = root.and_then(|root| full.strip_prefix(root).ok()?.to_str());
    match (root, name) {
        (Some(root), Some(name)) => Ok((root.to_owned(), name.replace('\\', "/"))),
        _ => Err(wrong(format!("{} must lie in a folder", model.display()))),
    }
}

fn clean(program: &Path, out: &Path, still: &Still) -> Result<Vec<[f32; 3]>> {
    let [rough, smooth] = ["rough.pfm", "smooth.pfm"].map(|end| out.with_extension(end));
    save_pfm(&rough, still.size, &still.light)?;
    let ran = Command::new(program)
        .arg("--hdr")
        .arg(&rough)
        .arg("-o")
        .arg(&smooth)
        .output()
        .map_err(Error::wrap("still.denoiser", program.display()))?;
    if !ran.status.success() {
        let text = String::from_utf8_lossy(&ran.stderr).into_owned();
        return Err(Error::new("still.denoiser", text));
    }
    let (size, light) = load_pfm(&smooth)?;
    for file in [rough, smooth] {
        std::fs::remove_file(&file).map_err(Error::wrap("still.denoiser", file.display()))?;
    }
    if size != still.size {
        return Err(Error::new("still.denoiser", "the denoiser changed the size"));
    }
    Ok(light)
}

fn apart(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    let gaps = a.iter().zip(b).map(|(a, b)| {
        let (a, b) = (Vec3::from_array(*a), Vec3::from_array(*b));
        f64::from((a - b).abs().element_sum() / (a + b).element_sum().max(1e-3))
    });
    (gaps.sum::<f64>() / a.len() as f64) as f32
}

fn check(
    gpu: &mut Gpu,
    renderer: &mut Renderer,
    view: &View,
    environment: &Environment,
    desc: &StillDesc,
) -> Result<()> {
    let mut take = |samples, first_sample| {
        let paths = PathSettings {
            first_sample,
            ..desc.paths
        };
        let desc = StillDesc {
            samples,
            paths,
            ..*desc
        };
        renderer.render_still(gpu, view, environment, &desc, |_| true)
    };
    let (few, first, second) = (take(32, 0)?, take(128, 0)?, take(128, 128)?);
    let same = take(128, 0)?;
    let [again, other] = [&same, &second].map(|still| apart(&first.light, &still.light));
    let shown = renderer.develop(gpu, view, environment, &first.light)?;
    let raw = StillDesc {
        paths: PathSettings {
            denoise: 0.0,
            ..desc.paths
        },
        samples: 128,
        ..*desc
    };
    let direct = renderer.render_still(gpu, view, environment, &raw, |_| true)?;
    let developed = support::difference(&shown, &direct.pixels, &vec![true; shown.len() / 4]);
    println!(
        "noise {:.4} after {}, {:.4} after {}, repeated {again:.5}, other samples {other:.5}, developed {developed:.2}",
        few.noise, few.samples, first.noise, first.samples
    );
    let ratio = few.noise / first.noise;
    if !(1.6..2.5).contains(&ratio) || again > 0.002 || other < again * 4.0 || developed > 0.5 {
        return Err(Error::new("still.check", "stills do not settle as they should"));
    }
    Ok(())
}

fn main() -> Result<()> {
    let options = parse()?;
    let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/still");
    let folder = options.out.parent().unwrap_or(Path::new("."));
    for folder in [&cache, folder] {
        std::fs::create_dir_all(folder).map_err(Error::wrap("still.folder", folder.display()))?;
    }
    let model = options.model.as_deref().map(locate).transpose()?;
    let root = model.as_ref().map(|(root, _)| root.as_path());
    let store = Arc::new(AssetStore::folder(root.unwrap_or(&cache), &cache));
    let (scene, [eye, target]) = match &model {
        Some((_, file)) => read_scene(&store, file)?,
        None => samples(),
    };
    let config = GpuConfig {
        validation: options.validation,
    };
    let window = None::<&thrust_platform::Window>;
    let mut gpu = if options.launch {
        Gpu::with_launches(config, window)?
    } else {
        Gpu::new(config, window)?
    };
    println!("{}, launches: {:?}", gpu.caps().name, gpu.caps().launches);
    let config = RendererConfig {
        output: options.size,
        target_milliseconds: 1000.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
    renderer.load_scene(&mut gpu, &scene, &store)?;
    let settings = Settings {
        texture_budget: 1024,
        depth_of_field: options.aperture,
        ..renderer.settings()
    };
    renderer.apply(&mut gpu, settings)?;
    renderer.focus_at(options.focus);
    if let Some(file) = &options.backdrop {
        renderer.set_backdrop(&mut gpu, Some(&Backdrop::load(file)?))?;
    }
    let (eye, target) = (options.eye.unwrap_or(eye), options.target.unwrap_or(target));
    let view = View {
        eye,
        forward: (target - eye).normalize(),
        vertical_fov: options.field,
        time: 0.0,
        delta: 1.0 / 60.0,
        reset: true,
        debug: 0,
    };
    let environment = Environment {
        hour: options.hour,
        cloud_cover: 0.2,
        ..Environment::default()
    };
    if options.check {
        check(&mut gpu, &mut renderer, &view, &environment, &options.desc)?;
    } else {
        let start = Instant::now();
        let mut told = Instant::now();
        let still = renderer.render_still(&mut gpu, &view, &environment, &options.desc, |progress| {
            if told.elapsed().as_secs() >= 5 {
                told = Instant::now();
                println!("{} of {} samples", progress.samples, options.desc.samples);
            }
            true
        })?;
        let mut pixels = still.pixels.clone();
        if let Some(program) = &options.denoiser {
            let light = clean(program, &options.out, &still)?;
            pixels = renderer.develop(&mut gpu, &view, &environment, &light)?;
        }
        save_png(&options.out, still.size, &pixels)?;
        save_hdr(&options.out.with_extension("hdr"), still.size, &still.light)?;
        println!(
            "{} samples, noise {:.2} %, {:.1} s, {}",
            still.samples,
            still.noise * 100.0,
            start.elapsed().as_secs_f32(),
            options.out.display()
        );
    }
    let messages = gpu.validation_messages();
    println!("validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("still.validation", "Vulkan reported problems"));
    }
    Ok(())
}
