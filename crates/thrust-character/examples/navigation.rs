use std::path::PathBuf;
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh as Shell, save_png};
use thrust_character::{Around, Character, Contact, Ground, Input, Mannequin, Settings};
use thrust_core::math::{Affine3A, Vec2, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Instance, InstanceId, Material, MaterialId, MeshId, Motion, Quality, Renderer,
    RendererConfig, SceneDesc, SceneHost, SceneMesh, View, Visibility,
};
use thrust_navigation::{Costs, Crowd, GROUND, Gait, Mesh, Path, Scenery, Search, Shape, Spot, State};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SIZE: [u32; 2] = [960, 640];
const COLUMNS: usize = 2;
const DELTA: f32 = 1.0 / 60.0;
const PEOPLE: usize = 24;
const TINTS: usize = 5;
const FIRST_TINT: usize = 4;
const LINE: usize = FIRST_TINT + TINTS;
const REACH: Vec3 = Vec3::splat(1.5);

fn walls() -> Vec<(Vec3, Vec3)> {
    let mut walls = vec![
        (vec3(9.0, 0.0, 4.0), vec3(9.2, 2.6, 8.4)),
        (vec3(9.0, 0.0, 9.6), vec3(9.2, 2.6, 14.0)),
        (vec3(9.0, 0.0, 4.0), vec3(17.0, 2.6, 4.2)),
        (vec3(9.0, 0.0, 13.8), vec3(17.0, 2.6, 14.0)),
        (vec3(16.8, 0.0, 4.0), vec3(17.0, 2.6, 11.0)),
        (vec3(16.8, 0.0, 12.2), vec3(17.0, 2.6, 14.0)),
        (vec3(13.0, 0.0, 4.0), vec3(13.2, 2.6, 7.0)),
        (vec3(13.0, 0.0, 8.2), vec3(13.2, 2.6, 14.0)),
        (vec3(19.0, 0.0, 15.0), vec3(25.0, 1.6, 21.0)),
        (vec3(4.0, 0.0, 15.0), vec3(6.0, 1.0, 16.0)),
        (vec3(4.5, 0.0, 3.0), vec3(5.5, 1.2, 5.0)),
        (vec3(20.5, 0.0, 6.0), vec3(21.5, 1.0, 9.0)),
        (vec3(11.0, 0.0, 17.5), vec3(12.0, 1.0, 18.5)),
    ];
    for step in 0..8 {
        let top = (step + 1) as f32 * 0.2;
        let near = 16.6 + step as f32 * 0.3;
        walls.push((vec3(near, 0.0, 17.0), vec3(19.0, top, 19.0)));
    }
    walls
}

fn block(low: Vec3, high: Vec3, material: usize) -> SceneMesh {
    let (center, half) = ((low + high) * 0.5, (high - low) * 0.5);
    let mut mesh = Shell::default();
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = side;
            let across = vec3(normal.y, normal.z, normal.x);
            let along = normal.cross(across);
            let corner = |a: f32, b: f32| (center + (normal + across * a + along * b) * half).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            mesh.quad(corners, [[0.0; 2]; 4], normal.to_array());
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn collide(scenery: &mut Scenery, mesh: &SceneMesh) {
    for (_, shell) in &mesh.parts {
        let points: Vec<Vec3> = shell
            .vertices
            .iter()
            .map(|vertex| Vec3::from(vertex.position))
            .collect();
        let triangles: Vec<[u32; 3]> = shell.indices.as_chunks::<3>().0.to_vec();
        scenery.add(&points, &triangles, GROUND);
    }
}

fn overlay(mesh: &Mesh) -> SceneMesh {
    let mut parts: Vec<(MaterialId, Shell)> = (0..TINTS)
        .map(|tint| (MaterialId(FIRST_TINT + tint), Shell::default()))
        .collect();
    for (index, (_, rect)) in mesh.rects().enumerate() {
        let (low, high) = (rect.low + 0.025, rect.high - 0.025);
        let corner = |x: f32, z: f32| [x, rect.height(Vec2::new(x, z)) + 0.03, z];
        let corners = [
            corner(low.x, high.y),
            corner(high.x, high.y),
            corner(high.x, low.y),
            corner(low.x, low.y),
        ];
        parts[index % TINTS]
            .1
            .quad(corners, [[0.0; 2]; 4], [0.0, 1.0, 0.0]);
    }
    SceneMesh {
        parts,
        flexible: false,
    }
}

fn ribbon(mesh: &Mesh, path: &Path, shell: &mut Shell) {
    for pair in path.turns().windows(2) {
        let (from, to) = (pair[0].spot.place, pair[1].spot.place);
        let way = to - from;
        let count = (way.length() / 0.2).ceil().max(1.0) as usize;
        let side = Vec3::Y.cross(way).normalize_or_zero() * 0.05;
        let mut spot = pair[0].spot;
        let mut last = from;
        for step in 1..=count {
            spot = mesh.slide(
                &spot,
                from + way * (step as f32 / count as f32),
                &Costs::default(),
            );
            let lift = Vec3::Y * 0.07;
            let corners = [last - side, spot.place - side, spot.place + side, last + side];
            shell.quad(
                corners.map(|corner| (corner + lift).to_array()),
                [[0.0; 2]; 4],
                [0.0, 1.0, 0.0],
            );
            last = spot.place;
        }
    }
}

struct Person {
    character: Character,
    contact: Contact,
    spot: Spot,
}

fn sheet(folder: &std::path::Path, shots: &[Vec<u8>]) -> Result<()> {
    let (width, height) = (SIZE[0] as usize / 2, SIZE[1] as usize / 2);
    let rows = shots.len().div_ceil(COLUMNS);
    let mut pixels = vec![255u8; width * COLUMNS * height * rows * 4];
    for (index, shot) in shots.iter().enumerate() {
        let (left, top) = (index % COLUMNS * width, index / COLUMNS * height);
        for y in 0..height {
            for x in 0..width {
                let from = (y * 2 * SIZE[0] as usize + x * 2) * 4;
                let to = ((top + y) * width * COLUMNS + left + x) * 4;
                for channel in 0..3 {
                    let sum = |at: usize| u32::from(shot[at + channel]) + u32::from(shot[at + 4 + channel]);
                    pixels[to + channel] = ((sum(from) + sum(from + SIZE[0] as usize * 4)) / 4) as u8;
                }
            }
        }
    }
    let size = [(width * COLUMNS) as u32, (height * rows) as u32];
    save_png(&folder.join("sheet.png"), size, &pixels)
}

fn main() -> Result<()> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/navigation");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    let mannequin = Mannequin::new();
    let mut meshes = vec![
        mannequin.scene_mesh([0, 1]),
        block(vec3(0.0, -0.3, 0.0), vec3(26.0, 0.0, 22.0), 2),
    ];
    meshes.extend(walls().into_iter().map(|(low, high)| block(low, high, 3)));
    let mut scenery = Scenery::new(Shape::default());
    meshes[1..].iter().for_each(|mesh| collide(&mut scenery, mesh));
    let mut mesh = Mesh::new(*scenery.shape(), 64)?;
    mesh.build(&mut scenery)?;
    let lost = || Error::new("example.place", "a place is not on the ground");
    let spot = |place: Vec3| mesh.nearest(place, REACH).ok_or_else(lost);

    let goals = [spot(vec3(15.0, 0.0, 11.5))?, spot(vec3(22.0, 1.6, 18.0))?];
    let mut crowd = Crowd::new(PEOPLE, 2048);
    let mut people = Vec::new();
    let mut ids = Vec::new();
    let settings = Settings::default();
    for index in 0..PEOPLE {
        let start = spot(vec3(
            1.2 + (index % 4) as f32 * 0.9,
            0.0,
            6.5 + (index / 4) as f32 * 1.1,
        ))?;
        ids.push(
            crowd
                .add(
                    start,
                    Gait {
                        speed: settings.walk,
                        ..Gait::default()
                    },
                )
                .ok_or_else(lost)?,
        );
        people.push(Person {
            character: Character::new(&mannequin, settings)?,
            contact: Contact {
                feet: start.place,
                grounded: true,
                ..Contact::default()
            },
            spot: start,
        });
    }
    let half = PEOPLE / 2;
    crowd.gather(&mesh, &ids[..half], goals[0]);
    crowd.gather(&mesh, &ids[half..], goals[1]);
    let (mut search, mut path) = (Search::new(2048), Path::new(64));
    let mut lines = Shell::default();
    for index in (0..PEOPLE).step_by(3) {
        let goal = goals[usize::from(index >= half)].place;
        search.path(
            &mesh,
            people[index].spot.place,
            goal,
            &Costs::default(),
            &mut path,
        );
        ribbon(&mesh, &path, &mut lines);
    }

    let plain = |color: [f32; 3]| Material {
        color,
        roughness: 0.85,
        ..Material::default()
    };
    let mut materials = Mannequin::materials().to_vec();
    materials.extend([plain([0.3, 0.31, 0.33]), plain([0.62, 0.55, 0.46])]);
    materials.extend(
        [
            [0.10, 0.36, 0.42],
            [0.12, 0.45, 0.33],
            [0.16, 0.30, 0.50],
            [0.20, 0.48, 0.45],
            [0.10, 0.40, 0.55],
        ]
        .map(plain),
    );
    materials.push(Material {
        emissive: 1.5,
        ..plain([1.0, 0.45, 0.05])
    });
    meshes.push(overlay(&mesh));
    meshes.push(SceneMesh {
        parts: vec![(MaterialId(LINE), lines)],
        flexible: false,
    });
    let place = |mesh, motion| Instance {
        mesh,
        transform: Affine3A::IDENTITY,
        visibility: Visibility::Solid,
        motion,
    };
    let mut instances: Vec<Instance> = (1..meshes.len())
        .map(|mesh| place(MeshId(mesh), Motion::Still))
        .collect();
    let first = instances.len();
    instances.extend((0..PEOPLE).map(|_| place(MeshId(0), Motion::Guided)));
    let desc = SceneDesc {
        materials,
        meshes,
        instances,
        skins: vec![mannequin.skin(0)],
        ..SceneDesc::default()
    };
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let config = RendererConfig {
        output: SIZE,
        quality: Quality::default(),
        coding: None,
    };
    let mut renderer = Renderer::new(context, &config)?;
    renderer.load_scene(&desc, &Arc::new(AssetStore::folder(&folder, &folder)))?;
    let environment = Environment {
        hour: 10.5,
        wind: 0.0,
        cloud_cover: 0.1,
        ..Environment::default()
    };
    let above = (vec3(13.0, 24.0, 30.0), vec3(13.0, 0.0, 10.5));
    let door = (vec3(4.5, 3.4, 14.5), vec3(9.6, 0.8, 8.6));
    let stairs = (vec3(14.5, 3.6, 22.5), vec3(18.5, 1.0, 17.5));
    let inside = (vec3(13.0, 8.0, 17.5), vec3(14.5, 0.0, 9.5));
    let terrace = (vec3(26.5, 5.5, 23.5), vec3(21.5, 1.5, 18.0));
    let shots = [
        (1, above),
        (330, door),
        (560, door),
        (900, stairs),
        (1100, above),
        (1500, inside),
        (1800, terrace),
        (1799, above),
    ];
    let mut pictures = vec![Vec::new(); shots.len()];
    for frame in 0..=1800 {
        for (id, person) in ids.iter().zip(&people) {
            crowd.put(*id, person.contact.feet, person.contact.velocity);
        }
        crowd.step(&mesh, &[], &[], DELTA);
        for (id, person) in ids.iter().zip(&mut people) {
            let view = person.character.memory.look.x;
            let input = Input::toward(crowd.wish(*id), view, &settings);
            let mut around = Around {
                ground: &mut |place| {
                    let spot = mesh.nearest(place, vec3(0.4, 0.6, 0.4))?;
                    Some(Ground {
                        height: spot.place.y,
                        normal: Vec3::Y,
                    })
                },
                free_way: &mut |_, _| 1.0,
            };
            let outcome = person
                .character
                .step(&input, &person.contact, DELTA, &mut around, |_| {});
            let from = person.spot.place;
            person.spot = mesh.slide(&person.spot, from + outcome.velocity * DELTA, &Costs::default());
            person.contact.feet = person.spot.place;
            person.contact.velocity = (person.spot.place - from) / DELTA;
        }
        for (index, _) in shots.iter().enumerate().filter(|(_, shot)| shot.0 == frame) {
            let (eye, target) = shots[index].1;
            for (index, person) in people.iter().enumerate() {
                renderer.guide(InstanceId(first + index), Some(person.character.place()));
                if let Some(actor) = renderer.actor(InstanceId(first + index)) {
                    actor.bones.copy_from_slice(person.character.matrices());
                }
            }
            let view = View {
                eye,
                forward: (target - eye).normalize(),
                vertical_fov: 0.8,
                time: frame as f32 * DELTA,
                delta: DELTA,
                reset: true,
                debug: 0,
            };
            (0..3).try_for_each(|_| renderer.render(&view, &environment))?;
            pictures[index] = renderer.read_picture()?;
            save_png(
                &folder.join(format!("{index}-{frame:04}.png")),
                SIZE,
                &pictures[index],
            )?;
        }
    }
    sheet(&folder, &pictures)?;
    let arrived = ids
        .iter()
        .filter(|id| crowd.state(**id) == State::Arrived)
        .count();
    let problems = renderer.problems()?;
    println!("{arrived} of {PEOPLE} arrived, errors and debug messages: {problems}");
    if problems > 0 || arrived < PEOPLE {
        return Err(Error::new("example.problems", "the picture or the walk is wrong"));
    }
    Ok(())
}
