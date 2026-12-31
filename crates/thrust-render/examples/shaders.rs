use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{env, fs, thread};
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_render::{
    Environment, Instance, Material, MaterialId, MeshId, Motion, Renderer, RendererConfig, SceneDesc,
    SceneMesh, Settings, View, Visibility,
};

const OUTPUT: [u32; 2] = [640, 360];
const BYTES: usize = (OUTPUT[0] * OUTPUT[1] * 4) as usize;
const LAST_LINE: &str = "images[frame->screen][id.xy] = float4(";
const SWAPS: u32 = 10;

struct Bench {
    gpu: Gpu,
    renderer: Renderer,
    readback: BufferId,
    folder: PathBuf,
}

fn floor() -> SceneDesc {
    let corners = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];
    let vertices = corners.map(|[x, z]: [f32; 2]| Vertex {
        position: [x * 40.0, 0.0, z * 40.0],
        normal: encode_normal([0.0, 1.0, 0.0]),
        uv: [x, z],
    });
    let mesh = Mesh {
        vertices: vertices.to_vec(),
        indices: vec![0, 2, 1, 1, 2, 3],
    };
    SceneDesc {
        materials: vec![Material::default()],
        meshes: vec![SceneMesh {
            parts: vec![(MaterialId(0), mesh)],
            flexible: false,
        }],
        instances: vec![Instance {
            mesh: MeshId(0),
            transform: Affine3A::IDENTITY,
            visibility: Visibility::Solid,
            motion: Motion::Still,
        }],
        ..SceneDesc::default()
    }
}

fn wrong(text: &str) -> Error {
    Error::new("shaders.sample", text)
}

impl Bench {
    fn picture(&mut self) -> Result<Vec<u8>> {
        let environment = Environment {
            hour: 12.0,
            ..Environment::default()
        };
        for frame in 0..4 {
            let view = View {
                eye: vec3(0.0, 3.0, 0.0),
                forward: Vec3::new(1.0, -0.2, 0.0).normalize(),
                vertical_fov: 1.0,
                time: 0.0,
                delta: 1.0 / 60.0,
                reset: false,
                debug: 0,
            };
            let mut commands = self.renderer.render(&mut self.gpu, &view, &environment)?;
            if frame == 3 {
                commands.copy_to_buffer(self.renderer.screen(), self.readback)?;
            }
            commands.submit()?;
        }
        self.gpu.read(self.readback, BYTES)
    }

    fn edit(&mut self, name: &str, from: &str, to: &str) -> Result<Vec<&'static str>> {
        let path = self.folder.join(name);
        let text = fs::read_to_string(&path).map_err(Error::wrap("shaders.sample", name))?;
        if !text.contains(from) {
            return Err(wrong("the shader has no such text"));
        }
        fs::write(&path, text.replace(from, to)).map_err(Error::wrap("shaders.sample", name))?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if let Some(names) = self.renderer.reload_shaders(&mut self.gpu)? {
                println!("{name}: {} shaders live after {:?}", names.len(), start.elapsed());
                return Ok(names);
            }
            thread::sleep(Duration::from_millis(1));
        }
        Err(wrong("the edit was not noticed"))
    }
}

fn check(condition: bool, text: &str) -> Result<()> {
    println!("{} {text}", if condition { "ok" } else { "FAIL" });
    condition.then_some(()).ok_or_else(|| wrong(text))
}

fn copy_shaders(folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    for entry in fs::read_dir(Renderer::shader_folder())? {
        let entry = entry?;
        fs::write(folder.join(entry.file_name()), fs::read(entry.path())?)?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/shader-sample");
    let folder = cache.join("shaders");
    copy_shaders(&folder).map_err(Error::wrap("shaders.sample", folder.display()))?;
    let store = Arc::new(AssetStore::folder(&cache, &cache));
    let validation = env::args().any(|argument| argument == "--validation");
    let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
    let config = RendererConfig {
        output: OUTPUT,
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
    renderer.load_scene(&mut gpu, &floor(), &store)?;
    let settings = Settings {
        raster: true,
        scale: Some(1.0),
        ..Settings::default()
    };
    renderer.apply(&mut gpu, settings)?;
    renderer.watch_shaders(&folder)?;
    let mut bench = Bench {
        readback: gpu.create_buffer(BYTES as u64, BufferKind::Readback)?,
        gpu,
        renderer,
        folder,
    };

    let is_red = |picture: &[u8]| {
        picture
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[..3] == [255, 0, 0])
    };
    let red = format!("{LAST_LINE}1.0, 0.0, 0.0, 1.0); float4 unused = float4(");
    check(!is_red(&bench.picture()?), "the picture starts normal")?;
    check(
        bench.edit("post.slang", LAST_LINE, &red)? == ["post"],
        "one edit compiles one shader",
    )?;
    check(is_red(&bench.picture()?), "the edit shows in the picture")?;
    let refused = bench.edit(
        "post.slang",
        "float4 unused",
        "float4 unused = missing; float4 other",
    );
    let error = refused.err().ok_or_else(|| wrong("a mistake was accepted"))?;
    check(
        error.code == "shader.compile" && error.message.contains("post.slang"),
        "a mistake names its file",
    )?;
    check(is_red(&bench.picture()?), "the last good shader keeps running")?;
    bench.edit(
        "post.slang",
        "float4 unused = missing; float4 other",
        "float4 unused",
    )?;
    bench.edit("post.slang", &red, LAST_LINE)?;
    check(!is_red(&bench.picture()?), "the picture is normal again")?;
    let drawn = bench.edit("cluster_fragment.slang", "return id;", "return id + 0 * 2;")?;
    check(drawn == ["cluster_fragment"], "a drawing shader is replaced")?;
    bench.picture()?;
    for swap in 0..SWAPS {
        let pair = [LAST_LINE, red.as_str()];
        let (from, to) = (pair[swap as usize % 2], pair[(swap as usize + 1) % 2]);
        bench.edit("post.slang", from, to)?;
        bench.picture()?;
    }
    check(bench.gpu.validation_messages() == 0, "no validation messages")
}
