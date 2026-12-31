mod support;

use std::sync::Arc;
use std::time::Instant;
use support::{SIZE, Stage, Timing, asked, cache, number};
use thrust_asset::{Carving, Mesh};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Detail, DetailDesc, DetailHost, DetailView, Environment, Instance, InstanceId, Material, MaterialId,
    MeshId, Motion, OpenGl, Quality, SceneDesc, SceneHost, SceneMesh, SceneRoom, Visibility,
};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const ROW: usize = 8;
const SPACING: f32 = 4.0;
const STEPS: usize = 900;
const DETAIL: DetailDesc = DetailDesc {
    pixels: 1.0,
    triangles: 3_000_000,
    threads: 4,
    per_frame: 32,
};

struct Host {
    stage: Stage<OpenGl>,
    places: Vec<Affine3A>,
}

struct Kept {
    mesh: usize,
    instance: Option<usize>,
}

fn single(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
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
        let mesh = self.stage.renderer.add_mesh(&single(1, patch.clone()))?;
        Ok(Some(Kept {
            mesh: mesh.0,
            instance: None,
        }))
    }

    fn show(&mut self, object: usize, kept: &mut Kept, shown: bool) -> Result<()> {
        if let Some(instance) = kept.instance.take() {
            self.stage.renderer.remove_instance(InstanceId(instance))?;
        }
        if shown {
            let instance = still(kept.mesh, self.places[object]);
            kept.instance = Some((self.stage.renderer.add_instance(&instance)?).0);
        }
        Ok(())
    }

    fn release(&mut self, _: usize, kept: Kept) -> Result<()> {
        self.stage.renderer.remove_mesh(MeshId(kept.mesh))
    }
}

fn scene() -> SceneDesc {
    let mut ground = Mesh::default();
    let corners = [[-1.0, -1.0], [-1.0, 1.0], [1.0, 1.0], [1.0, -1.0]];
    let corners = corners.map(|[x, z]| [x * 200.0, 0.0, z * 200.0]);
    ground.quad(corners, [[0.0; 2]; 4], [0.0, 1.0, 0.0]);
    let colored = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    SceneDesc {
        materials: vec![
            colored([0.2, 0.22, 0.19], 0.95),
            colored([0.45, 0.42, 0.37], 0.85),
        ],
        meshes: vec![single(0, ground)],
        instances: vec![still(0, Affine3A::IDENTITY)],
        room: SceneRoom {
            instances: 5000,
            meshes: 5000,
            parts: 5000,
            materials: 0,
            lamps: 0,
            decals: 0,
            megabytes: 256,
            upload_megabytes: 8,
        },
        ..SceneDesc::default()
    }
}

fn view(stage: &Stage<OpenGl>) -> DetailView {
    let view = stage.view();
    DetailView {
        eye: view.eye,
        forward: view.forward,
        half_angle: DetailView::half_angle(view.vertical_fov, SIZE),
        pixels_per_radian: DetailView::pixels_per_radian(view.vertical_fov, SIZE),
    }
}

fn fly(detail: &mut Detail<Host>, host: &mut Host, long: f32) -> Result<()> {
    let mut timing = Timing::default();
    let mut follows = Vec::with_capacity(STEPS);
    let (mut most, mut drawn) = (0, 0);
    for step in 0..STEPS {
        let along = step as f32 / STEPS as f32;
        let at = |along: f32| vec3((along * 9.0).sin() * SPACING * 1.5, 2.0, (along - 0.5) * long);
        host.stage.eye = at(along);
        host.stage.target = at(along + 0.05) - Vec3::Y * 0.5;
        let start = Instant::now();
        let view = view(&host.stage);
        detail.follow(&view, host)?;
        follows.push(start.elapsed().as_secs_f32() * 1000.0);
        host.stage.draw(Some(&mut timing))?;
        most = most.max(detail.stats().resident_triangles);
        drawn = drawn.max(detail.stats().shown_triangles);
    }
    follows.sort_unstable_by(f32::total_cmp);
    println!(
        "follow {:.2} ms in the middle, {:.2} ms at most",
        follows[STEPS / 2],
        follows[STEPS - 1]
    );
    println!("{drawn} triangles shown and {most} in memory at most");
    timing.report("flight");
    if most > DETAIL.triangles {
        return Err(Error::new("stones.memory", "memory grows"));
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-stones")?, context, Quality::desktop())?;
    stage.environment = Environment {
        hour: 11.0,
        cloud_cover: 0.1,
        ..Environment::default()
    };
    stage.load(&scene())?;
    let mut host = Host {
        stage,
        places: Vec::new(),
    };
    let mut detail = Detail::new(DETAIL)?;
    let folder = cache("stones")?;
    let count = number("--stones", 48usize);
    let long = count.div_ceil(ROW) as f32 * SPACING;
    let mut triangles = 0;
    for index in 0..count {
        let carving = Arc::new(Carving::open(&folder.join(format!("stone-{index}.bin")))?);
        triangles += carving.triangles();
        let [x, z] = [index % ROW, index / ROW].map(|side| (side as f32 + 0.5) * SPACING);
        let place = vec3(x - ROW as f32 * SPACING / 2.0, 1.0, z - long / 2.0);
        let transform = Affine3A::from_rotation_translation(Quat::from_rotation_y(index as f32), place);
        host.places.push(transform);
        detail.add(carving, transform);
    }
    println!("{count} stones with {triangles} triangles");
    for (index, eye) in [vec3(-20.0, 8.0, -long * 0.7), vec3(0.4, 1.8, 0.0)]
        .into_iter()
        .enumerate()
    {
        host.stage.eye = eye;
        host.stage.target = vec3(1.0 + index as f32, 1.0, if index == 0 { 0.0 } else { 3.0 });
        let view = view(&host.stage);
        detail.finish(&view, &mut host)?;
        for _ in 0..30 {
            host.stage.draw(None)?;
        }
        host.stage.picture(&format!("view-{index}"))?;
        println!("{:?}", detail.stats());
    }
    fly(&mut detail, &mut host, long)?;
    detail.clear(&mut host)?;
    host.stage.finish()
}
