mod support;

use std::sync::Arc;
use support::scene::block;
use support::{SIZE, Stage, asked, cache};
use thrust_asset::{AssetStore, Mesh, save_png};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Instance, InstanceId, Material, MaterialFlags, MaterialId, MeshId, Motion, OpenGl, Quality,
    SceneDesc, SceneHost, SceneMesh, SceneRoom, View, Visibility,
};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SETTLING: u32 = 40;
const EYE: Vec3 = vec3(0.0, 2.0, 6.0);
const MIDDLE: Vec3 = vec3(0.0, 1.0, 0.0);

struct Guest {
    material: usize,
    mesh: usize,
    instance: usize,
}

fn colored(color: [f32; 3]) -> Material {
    Material {
        color,
        ..Material::default()
    }
}

fn solid(low: Vec3, high: Vec3, material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    block(&mut mesh, low, high, 1.0);
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn standing(mesh: usize) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::IDENTITY,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

fn furnish(host: &mut dyn SceneHost, store: &Arc<AssetStore>) -> Result<()> {
    let floor = solid(vec3(-20.0, -0.5, -20.0), vec3(20.0, 0.0, 20.0), 0);
    let desc = SceneDesc {
        materials: vec![colored([0.4; 3])],
        meshes: vec![floor],
        instances: vec![standing(0)],
        room: SceneRoom {
            instances: 4,
            meshes: 4,
            parts: 4,
            materials: 4,
            megabytes: 16,
            upload_megabytes: 4,
            ..SceneRoom::default()
        },
        later_flags: Some(MaterialFlags::NONE),
        ..SceneDesc::default()
    };
    host.load_scene(&desc, store).map(|_| ())
}

fn invite(host: &mut dyn SceneHost) -> Result<Guest> {
    let material = host.add_material(&colored([0.8, 0.02, 0.02]))?;
    let mesh = host.add_mesh(&solid(vec3(-1.0, 0.0, -1.0), vec3(1.0, 2.0, 1.0), material.0))?;
    let instance = host.add_instance(&standing(mesh.0))?;
    Ok(Guest {
        material: material.0,
        mesh: mesh.0,
        instance: instance.0,
    })
}

fn dismiss(host: &mut dyn SceneHost, guest: &Guest) -> Result<()> {
    if host.remove_mesh(MeshId(guest.mesh)).is_ok() {
        return Err(Error::new("hosted.mesh", "a mesh in use was removed"));
    }
    host.remove_instance(InstanceId(guest.instance))?;
    host.remove_mesh(MeshId(guest.mesh))?;
    host.remove_material(MaterialId(guest.material))?;
    if host.remove_instance(InstanceId(guest.instance)).is_ok() {
        return Err(Error::new("hosted.instance", "an instance was removed twice"));
    }
    Ok(())
}

fn redness(pixels: &[u8]) -> f32 {
    let [width, height] = SIZE.map(|side| side as usize);
    let at = (height / 2 * width + width / 2) * 4;
    f32::from(pixels[at]) / f32::from(pixels[at + 1].max(pixels[at + 2]).max(1))
}

fn judge(name: &str, [empty, full, left]: [&[u8]; 3]) -> Result<()> {
    let seen = [empty, full, left].map(redness);
    println!(
        "{name}: red to the other colours, before {:.2}, with the box {:.2}, after {:.2}",
        seen[0], seen[1], seen[2]
    );
    if seen[0] > 1.5 || seen[1] < 2.0 || seen[2] > 1.5 {
        return Err(Error::new(
            "hosted.picture",
            format!("{name} does not show the box when it should"),
        ));
    }
    Ok(())
}

fn drawn(store: &Arc<AssetStore>) -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let mut stage = Stage::<OpenGl>::new(cache("hosted")?, context, Quality::desktop())?;
    (stage.eye, stage.target) = (EYE, MIDDLE);
    let settled = |stage: &mut Stage<OpenGl>, name: &str| {
        for _ in 1..SETTLING {
            stage.draw(None)?;
        }
        stage.picture(name)
    };
    furnish(&mut stage.renderer, store)?;
    let empty = settled(&mut stage, "drawn-before")?;
    let guest = invite(&mut stage.renderer)?;
    let full = settled(&mut stage, "drawn-with")?;
    dismiss(&mut stage.renderer, &guest)?;
    let left = settled(&mut stage, "drawn-after")?;
    stage.finish()?;
    judge("OpenGL", [&empty, &full, &left])
}

fn traced(store: &Arc<AssetStore>) -> Result<()> {
    let validation = asked("--validation");
    let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
    let config = thrust_render::RendererConfig {
        output: SIZE,
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = thrust_render::Renderer::new(&mut gpu, &config, store)?;
    let bytes = SIZE[0] as usize * SIZE[1] as usize * 4;
    let readback = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
    let folder = cache("hosted")?;
    let settled = |renderer: &mut thrust_render::Renderer, gpu: &mut Gpu, name: &str| {
        for frame in 0..SETTLING {
            let view = View {
                eye: EYE,
                forward: (MIDDLE - EYE).normalize(),
                vertical_fov: 0.9,
                time: frame as f32 / 60.0,
                delta: 1.0 / 60.0,
                reset: frame == 0,
                debug: 0,
            };
            let mut commands = renderer.render(gpu, &view, &Environment::default())?;
            if frame + 1 == SETTLING {
                commands.copy_to_buffer(renderer.screen(), readback)?;
            }
            commands.submit()?;
        }
        let pixels = gpu.read(readback, bytes)?;
        save_png(&folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok::<_, Error>(pixels)
    };
    furnish(&mut renderer.host(&mut gpu), store)?;
    let empty = settled(&mut renderer, &mut gpu, "traced-before")?;
    let guest = invite(&mut renderer.host(&mut gpu))?;
    let full = settled(&mut renderer, &mut gpu, "traced-with")?;
    dismiss(&mut renderer.host(&mut gpu), &guest)?;
    let left = settled(&mut renderer, &mut gpu, "traced-after")?;
    let messages = gpu.validation_messages();
    println!("Vulkan validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("hosted.validation", "Vulkan reported problems"));
    }
    judge("Vulkan", [&empty, &full, &left])
}

fn main() -> Result<()> {
    let folder = cache("hosted")?;
    let store = Arc::new(AssetStore::folder(&folder, &folder));
    drawn(&store)?;
    traced(&store)
}
