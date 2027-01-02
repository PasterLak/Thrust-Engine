use crate::planets::{SUN, shots, system};
use crate::scene::{ball, block, placed};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::Path;
use std::sync::Arc;
use thrust_asset::{AssetStore, Influence, Mesh, MorphDelta, Splat, Splats, Vertex, encode_normal};
use thrust_core::Result;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::world::Origin;
use thrust_platform::{Flow, Host, Input, Window, WindowConfig, arguments, log};
use thrust_raster::{
    Backend, Board, Burst, Decal, Effects, Environment, Film, Impact, InstanceId, Lamp, Material,
    MaterialFlags, MaterialId, MeshId, Motion, Overlay, Painter, ParticleExtras, ParticleKind, ParticleRoom,
    ParticleShape, Quality, Renderer, RendererConfig, SceneDesc, SceneHost, SceneMesh, SceneRoom, Skin,
    SkinPart, Space, SplatPlace, View,
};

const FONT: &[u8] = include_bytes!("../../../thrust-text/tests/fonts/devanagari.ttf");
const PLAYED: usize = 60;
const TOLD: usize = 90;
const TUBE: usize = 7;
const RINGS: u32 = 24;
const SIDES: u32 = 16;

struct Parade<B: Backend> {
    open: fn(&Window) -> Result<B::Context>,
    stage: Option<(Renderer<B>, Painter<B::Canvas>)>,
    eye: Vec3,
    target: Vec3,
    environment: Environment,
    frame: usize,
    planet: Option<String>,
    rich: bool,
    bent: bool,
}

fn color(color: [f32; 3], roughness: f32) -> Material {
    Material {
        color,
        roughness,
        ..Material::default()
    }
}

fn pane(half: [f32; 2]) -> Mesh {
    let [x, y] = half;
    let mut mesh = Mesh::default();
    mesh.quad(
        [[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        [0.0, 0.0, 1.0],
    );
    mesh
}

fn tube() -> (Mesh, SkinPart) {
    let mut mesh = Mesh::default();
    let mut part = SkinPart {
        morphs: vec![Vec::new()],
        ..SkinPart::default()
    };
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        for side in 0..=SIDES {
            let angle = side as f32 / SIDES as f32 * TAU;
            let out = vec3(angle.cos(), 0.0, angle.sin());
            mesh.vertices.push(Vertex {
                position: (out * 0.2 + Vec3::Y * up * 1.8).to_array(),
                normal: encode_normal(out.to_array()),
                uv: [angle, up],
            });
            let upper = (up * 65535.0) as u16;
            part.influences.push(Influence {
                binds: [0, 1, 0, 0],
                weights: [u16::MAX - upper, upper, 0, 0],
            });
            let bulge = (-(up - 0.5).powi(2) * 60.0).exp() * 0.25;
            part.morphs[0].push(MorphDelta {
                position: (out * bulge).to_array(),
                normal: 511 | 511 << 10 | 511 << 20,
            });
        }
    }
    let row = SIDES + 1;
    for corner in (0..RINGS).flat_map(|ring| (0..SIDES).map(move |side| ring * row + side)) {
        let above = corner + row;
        mesh.indices
            .extend([corner, above, corner + 1, corner + 1, above, above + 1]);
    }
    (mesh, part)
}

fn kinds() -> Vec<ParticleKind> {
    let kind = ParticleKind::default;
    vec![
        ParticleKind {
            color: [vec3(1.0, 0.55, 0.18), vec3(1.0, 0.16, 0.02)],
            size: [0.3, 0.08],
            glow: 9.0,
            opacity: 0.0,
            gravity: -0.12,
            ..kind()
        },
        ParticleKind {
            shape: ParticleShape::Chip,
            color: [vec3(0.35, 0.22, 0.12); 2],
            size: [0.16; 2],
            impact: Impact::Bounce(0.3),
            spin: 8.0,
            ..kind()
        },
        ParticleKind {
            color: [vec3(0.5, 0.75, 1.0), vec3(0.25, 0.35, 1.0)],
            size: [0.12, 0.1],
            glow: 60.0,
            opacity: 0.0,
            gravity: 0.4,
            trail: 0.7,
            ..kind()
        },
    ]
}

fn scene() -> SceneDesc {
    let steel = Material {
        metal: 1.0,
        ..color([0.9; 3], 0.02)
    };
    let flagged = |flags, look| Material { flags, ..look };
    let glass = Material {
        ior: 1.5,
        ..flagged(MaterialFlags::GLASS, color([0.4, 0.8, 0.9], 0.02))
    };
    let (tube, bent) = tube();
    let mut crate_box = Mesh::default();
    block(&mut crate_box, Vec3::splat(-0.4), Vec3::splat(0.4), 1.0);
    let parts = [
        (color([0.5; 3], 0.9), pane([20.0, 20.0])),
        (steel.clone(), pane([1.5, 1.0])),
        (glass, pane([0.6, 1.0])),
        (color([0.8, 0.2, 0.1], 0.4), ball(24)),
        (steel, ball(24)),
        (color([0.1, 0.3, 0.9], 0.8), crate_box),
        (
            flagged(MaterialFlags::SEA, color([1.0; 3], 0.05)),
            pane([2.0, 1.2]),
        ),
        (color([0.7, 0.25, 0.15], 0.5), tube),
    ];
    let numbered = parts.into_iter().enumerate();
    let (materials, meshes) = numbered
        .map(|(index, (material, mesh))| (material, SceneMesh::new(MaterialId(index), mesh)))
        .unzip();
    let still = |mesh, place, size| placed(mesh, place, 0.0, size, Motion::Still);
    let mut floor = still(0, Vec3::ZERO, 1.0);
    floor.transform = Affine3A::from_quat(Quat::from_rotation_x(-FRAC_PI_2));
    let mut water = still(6, Vec3::ZERO, 1.0);
    water.transform =
        Affine3A::from_rotation_translation(Quat::from_rotation_x(-FRAC_PI_2), vec3(-2.6, 0.05, 1.0));
    SceneDesc {
        materials,
        meshes,
        instances: vec![
            floor,
            still(1, vec3(-1.2, 1.2, -3.0), 1.0),
            still(2, vec3(1.4, 1.0, -0.6), 1.0),
            still(3, vec3(0.0, 0.5, -1.0), 0.4),
            still(4, vec3(2.6, 0.7, -1.6), 0.6),
            still(5, vec3(-3.4, 0.4, -1.4), 1.0),
            water,
            still(TUBE, vec3(-1.6, 0.0, -1.0), 1.0),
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
        skins: vec![Skin {
            mesh: MeshId(TUBE),
            bones: 2,
            morphs: 1,
            parts: vec![bent],
        }],
        particles: ParticleRoom {
            kinds: kinds(),
            capacity: 4096,
        },
        particle_extras: ParticleExtras {
            traced: false,
            lamps: 8,
            trails: 128,
            models: 0,
        },
        ..SceneDesc::default()
    }
}

fn station() -> SceneDesc {
    SceneDesc {
        materials: vec![color([0.8, 0.3, 0.1], 0.4)],
        meshes: vec![SceneMesh::new(MaterialId(0), ball(24))],
        ..SceneDesc::default()
    }
}

fn shell(count: usize) -> Vec<Splat> {
    let size = 0.9 / (count as f32).sqrt();
    let splat = |index: usize| {
        let height = 1.0 - 2.0 * (index as f32 + 0.5) / count as f32;
        let turn = index as f32 * 2.399_963;
        let around = (1.0 - height * height).sqrt();
        let out = vec3(around * turn.cos(), height, around * turn.sin());
        let stripe = (out.y * 12.0 + out.x * 5.0).sin() * 0.5 + 0.5;
        Splat {
            place: out * 0.5,
            scale: vec3(size, size, size * 0.1),
            turn: Quat::from_rotation_arc(Vec3::Z, out),
            color: [0.15 + 0.8 * stripe, 0.55, 0.95 - 0.7 * stripe],
            opacity: 0.95,
        }
    };
    (0..count).map(splat).collect()
}

fn bursts() -> [Burst; 3] {
    let burst = |kind, place, speed, life| Burst {
        kind,
        count: 3,
        position: place,
        spread: 0.6,
        speed,
        life,
        ..Burst::default()
    };
    [
        burst(0, vec3(0.3, 0.25, 0.4), [0.4, 1.4], [0.6, 1.1]),
        burst(1, vec3(0.9, 1.6, 0.6), [1.0, 2.0], [2.0; 2]),
        burst(2, vec3(-0.4, 0.3, 0.2), [3.0, 4.0], [1.5; 2]),
    ]
}

impl<B: Backend> Parade<B> {
    fn hang(&self, renderer: &mut Renderer<B>) -> Result<()> {
        renderer.load_scene(
            &scene(),
            &Arc::new(AssetStore::folder(Path::new("none"), Path::new("none"))),
        )?;
        renderer.add_decal(&Decal {
            transform: Affine3A::from_scale_rotation_translation(
                vec3(0.9, 0.9, 0.4),
                Quat::from_rotation_x(-FRAC_PI_2),
                vec3(0.0, 0.0, 0.8),
            ),
            material: MaterialId(5),
            opacity: 0.9,
        })?;
        let cloud = renderer.add_splats(&Splats::collect(shell(4000).into_iter(), "shell")?)?;
        let place = SplatPlace {
            transform: Affine3A::from_translation(vec3(3.2, 1.9, -1.0)),
            opacity: 1.0,
            brightness: 1.0,
        };
        renderer.place_splats(cloud, Some(place))?;
        let mut picture = Overlay::new(FONT, [240, 100])?;
        picture.clear([20, 60, 120, 90]);
        picture.round([20.0, 20.0, 200.0, 60.0], 12.0, [240, 200, 60, 230]);
        renderer.paint_board(0, &picture)?;
        let mut corner = Overlay::blank([240, 135]);
        corner.round([190.0, 105.0, 44.0, 24.0], 6.0, [240, 200, 60, 230]);
        renderer.show_overlay(Some(&corner))?;
        let board = |place, size| Board {
            transform: Affine3A::from_translation(place),
            size,
            opacity: 0.8,
        };
        renderer.place_board(0, Some(board(vec3(1.6, 2.1, 0.6), [1.0, 0.4])))?;
        let eye = vec3(-2.6, 2.6, 4.5);
        let film = Film {
            eye,
            forward: (vec3(0.6, 0.8, -1.0) - eye).normalize(),
            up: Vec3::Y,
            vertical_fov: 0.8,
            size: [320, 180],
        };
        renderer.film_board(1, Some(&film))?;
        renderer.place_board(1, Some(board(vec3(-2.2, 2.4, 0.2), [1.6, 0.9])))
    }

    fn travel(&mut self, renderer: &mut Renderer<B>, name: &str) -> Result<()> {
        renderer.load_scene(
            &station(),
            &Arc::new(AssetStore::folder(Path::new("none"), Path::new("none"))),
        )?;
        let globes = system();
        let Some(shot) = shots(&globes).into_iter().find(|shot| shot.name == name) else {
            return Ok(());
        };
        let origin = Origin::near(shot.eye);
        renderer.set_origin(origin);
        self.eye = origin.local(shot.eye);
        self.target = self.eye + shot.target.normalize().as_vec3();
        self.environment = Environment {
            cloud_cover: 0.1,
            ..Environment::default()
        };
        renderer.set_space(Some(&Space {
            globes,
            star: SUN,
            air: shot.air,
        }))
    }

    fn act(&self, renderer: &mut Renderer<B>) -> Result<()> {
        if self.planet.is_some() || self.frame >= PLAYED {
            return Ok(());
        }
        if let Some(actor) = renderer.actor(InstanceId(TUBE)) {
            let lean = Quat::from_rotation_z(-0.5);
            actor.bones[1] = Affine3A::from_quat(lean) * actor.bones[0];
            actor.morphs[0] = 0.8;
        }
        if self.frame.is_multiple_of(4) {
            for burst in bursts() {
                renderer.burst(&burst)?;
            }
        }
        Ok(())
    }
}

fn label<C: thrust_raster::Canvas>(painter: &mut Painter<C>) -> Result<()> {
    painter.begin();
    painter.rect([20.0, 660.0, 300.0, 40.0], [10, 20, 30, 200]);
    painter.rect([24.0, 664.0, 32.0, 32.0], [240, 160, 40, 255]);
    painter
        .text("1234 567", [70.0, 664.0], 28, [255; 4], 240.0)
        .map(|_| ())
}

impl<B: Backend> Host for Parade<B> {
    fn start(&mut self, window: &Window) -> Result<()> {
        let quality = Quality {
            lamp_shadows: 12,
            reflections: 128,
            mirror_scale: 0.7,
            occlusion: self.rich,
            soft_shadows: self.rich,
            shafts: if self.rich { 12 } else { 0 },
            motion_blur: if self.rich { 8 } else { 0 },
            ..Quality::desktop()
        };
        let config = RendererConfig {
            output: window.size(),
            quality,
            coding: None,
        };
        let mut renderer = Renderer::<B>::new((self.open)(window)?, &config)?;
        log(&renderer.device_name()?);
        match self.planet.take() {
            Some(name) => {
                self.travel(&mut renderer, &name)?;
                self.planet = Some(name);
            }
            None => self.hang(&mut renderer)?,
        }
        if self.rich {
            renderer.set_effects(Effects {
                occlusion: 1.0,
                shafts: 0.5,
                sun_radius: 0.03,
                motion_blur: 0.5,
                contrast: 1.15,
                saturation: 1.1,
                ..Effects::default()
            });
        }
        if self.bent {
            renderer.set_effects(Effects {
                panini: 1.0,
                ..Effects::default()
            });
        }
        let painter = renderer.painter(FONT.to_vec(), 64)?;
        self.stage = Some((renderer, painter));
        Ok(())
    }

    fn frame(&mut self, window: &Window, _: &Input) -> Result<Flow> {
        let Some((mut renderer, mut painter)) = self.stage.take() else {
            return Ok(Flow::Exit);
        };
        self.act(&mut renderer)?;
        let playing = self.frame < PLAYED;
        let view = View {
            eye: self.eye,
            forward: (self.target - self.eye).normalize(),
            vertical_fov: if self.bent { 1.15 } else { 0.9 },
            time: self.frame.min(PLAYED) as f32 / 60.0,
            delta: if playing { 1.0 / 60.0 } else { 0.0 },
            reset: self.frame == 0,
            debug: 0,
        };
        renderer.resize(window.size())?;
        renderer.render(&view, &self.environment)?;
        label(&mut painter)?;
        renderer.paint(&mut painter)?;
        renderer.present()?;
        self.frame += 1;
        if self.frame == TOLD {
            log(&format!(
                "report problems {} {:?}",
                renderer.problems()?,
                renderer.stats()
            ));
        }
        self.stage = Some((renderer, painter));
        Ok(Flow::Continue)
    }
}

pub fn start<B: Backend>(open: fn(&Window) -> Result<B::Context>) -> Result<()> {
    let config = WindowConfig {
        title: "Thrust parade".into(),
        width: 1280,
        height: 720,
    };
    let planet = arguments().into_iter().skip_while(|word| word != "planet").nth(1);
    let mut parade = Parade::<B> {
        open,
        stage: None,
        eye: vec3(0.6, 1.7, 4.2),
        target: vec3(0.4, 1.0, -1.5),
        environment: Environment {
            hour: 17.0,
            ..Environment::default()
        },
        frame: 0,
        planet,
        rich: arguments().iter().any(|word| word == "rich"),
        bent: arguments().iter().any(|word| word == "panini"),
    };
    thrust_platform::run(config, &mut parade)
}
