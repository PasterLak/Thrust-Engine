use super::{FORMAT, HEAD, SOLVER, head};
use crate::rigid::copying::tests::{run, scene};
use crate::{
    BodyDesc, BreakDesc, Controls, JointDesc, JointKind, Motor, Piece, RigidBodies, Seam, Shape, SoftDesc,
    SwellDesc, VehicleDesc, WaterDesc, WheelDesc,
};
use std::path::PathBuf;
use std::process::Command;
use thrust_core::Fnv;
use thrust_core::math::{Quat, Vec3, vec3};

const CHILD: &str = "THRUST_KEPT_WORLD";

fn corners(half: Vec3) -> impl Iterator<Item = Vec3> + Clone {
    let side = |index: usize, bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
    (0..8).map(move |index| vec3(side(index, 0), side(index, 1), side(index, 2)) * half)
}

fn body(position: Vec3, mass: f32) -> BodyDesc {
    BodyDesc {
        rotation: Quat::from_rotation_z(0.2),
        position,
        mass,
        friction: 0.5,
        bounce: 0.1,
        drag: 0.1,
        buoyancy: 1.0,
    }
}

fn add_jelly(bodies: &mut RigidBodies) {
    let points: Vec<Vec3> = corners(Vec3::splat(0.15)).collect();
    let faces = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    let desc = SoftDesc {
        position: vec3(4.0, 1.5, 0.0),
        mass: 5.0,
        cell: 0.1,
        ..SoftDesc::default()
    };
    assert!(bodies.add_soft(&points, &faces, &desc).is_some());
}

fn add_car(bodies: &mut RigidBodies) {
    let wheels = [(-1.0, -1.3), (1.0, -1.3), (-1.0, 1.3), (1.0, 1.3)].map(|(x, z)| WheelDesc {
        mount: vec3(x * 0.8, 0.0, z),
        radius: 0.34,
        travel: 0.25,
        steers: z < 0.0,
        driven: z > 0.0,
        handbrake: z > 0.0,
    });
    let car = bodies.add_vehicle(&VehicleDesc {
        shape: &Shape::hull(corners(vec3(0.85, 0.35, 2.0))).unwrap(),
        body: BodyDesc {
            rotation: Quat::IDENTITY,
            ..body(vec3(9.0, 1.0, 0.0), 1200.0)
        },
        center: vec3(0.0, -0.2, 0.0),
        wheels: &wheels,
        sag: 0.4,
        damping: 0.5,
        grip: 1.1,
        force: 8000.0,
        power: 140_000.0,
        fastest: 55.0,
        brake: 16_000.0,
        steering: 0.6,
    });
    bodies.drive(
        car,
        Controls {
            throttle: 1.0,
            ..Controls::default()
        },
    );
}

fn everything() -> RigidBodies {
    let mut bodies = scene();
    add_jelly(&mut bodies);
    add_car(&mut bodies);
    let water = bodies.add_water(&WaterDesc {
        most: 600,
        ..WaterDesc::default()
    });
    bodies.fill(water, vec3(-4.5, 0.1, -0.2), vec3(-4.0, 0.6, 0.3));
    let ball = Shape::ball(Vec3::ZERO, 0.2);
    let wheel = bodies.add(&ball, body(vec3(-8.0, 3.0, 0.0), 2.0));
    let kind = JointKind::Hinge {
        axis: Vec3::Y,
        limits: None,
    };
    let joint = bodies
        .join(&JointDesc::to_world(wheel, Vec3::ZERO, kind))
        .unwrap();
    bodies.power(
        joint,
        Motor::Speed {
            goal: 2.0,
            most: 50.0,
        },
    );
    bodies.release(wheel, Vec3::ZERO, Vec3::ZERO);
    let half = Vec3::splat(0.2);
    let pieces = [-0.2f32, 0.2].map(|x| Piece {
        shape: Shape::hull(corners(half).map(move |corner| corner + Vec3::X * x)).unwrap(),
        center: Vec3::X * x,
        mass: 1.0,
        anchored: false,
    });
    let seams = [Seam {
        pieces: [0, 1],
        middle: Vec3::ZERO,
        strength: 3.0,
    }];
    bodies.add_breakable(
        &pieces,
        &seams,
        &BreakDesc {
            rotation: Quat::IDENTITY,
            position: vec3(-10.0, 4.0, 0.0),
            friction: 0.7,
            bounce: 0.0,
            drag: 0.1,
            buoyancy: 1.0,
            reach: 0.45,
        },
    );
    bodies.add_zone(&Shape::ball(Vec3::ZERO, 1.0), Quat::IDENTITY, vec3(0.0, 1.0, 0.0));
    bodies.set_swell(Some(SwellDesc::default()));
    bodies
}

fn ahead(bodies: &mut RigidBodies) -> u64 {
    let mut sum = Fnv::default();
    for (index, place) in run(bodies, 90) {
        sum = sum.write(&index.to_le_bytes());
        for part in place {
            sum = sum.write(&part.to_le_bytes());
        }
    }
    for place in bodies.water_drops(0) {
        sum = place
            .to_array()
            .iter()
            .fold(sum, |sum, part| sum.write(&part.to_le_bytes()));
    }
    sum.finish()
}

#[test]
fn a_kept_world_goes_on_bit_by_bit() {
    let mut bodies = everything();
    for frames in [1, 30, 200] {
        run(&mut bodies, frames);
        let bytes = bodies.to_bytes().unwrap();
        let mut again = RigidBodies::from_bytes(&bytes).unwrap();
        assert_eq!(again.to_bytes().unwrap().len(), bytes.len());
        let wanted = ahead(&mut bodies.clone());
        assert_eq!(ahead(&mut again), wanted, "kept after {frames}");
        let mut original = bodies;
        bodies = original.clone();
        assert_eq!(ahead(&mut original), wanted, "copied after {frames}");
    }
}

#[test]
fn a_new_process_goes_on_from_the_bytes() {
    if let Some(path) = std::env::var_os(CHILD) {
        let bytes = std::fs::read(path).unwrap();
        println!("sum {}", ahead(&mut RigidBodies::from_bytes(&bytes).unwrap()));
        return;
    }
    let mut bodies = everything();
    run(&mut bodies, 40);
    let path: PathBuf = std::env::temp_dir().join(format!("thrust-world-{}.bin", std::process::id()));
    std::fs::write(&path, bodies.to_bytes().unwrap()).unwrap();
    let name = "rigid::keeping::tests::a_new_process_goes_on_from_the_bytes";
    let child = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--nocapture"])
        .env(CHILD, &path)
        .output()
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let told = String::from_utf8_lossy(&child.stdout).into_owned();
    assert!(told.contains(&format!("sum {}", ahead(&mut bodies))), "{told}");
}

#[test]
fn other_and_damaged_bytes_are_refused() {
    let bytes = scene().to_bytes().unwrap();
    let mut other = bytes.clone();
    other[8] ^= 1;
    let text = |bytes: &[u8]| RigidBodies::from_bytes(bytes).err().unwrap().to_string();
    assert!(text(&other).contains("another version"));
    assert!(text(&bytes[..bytes.len() - 1]).contains("damaged"));
    assert!(text(b"short").contains("no bytes"));
    thrust_counting::harm(&bytes, 200, 1 << 26, |bytes| {
        let _ = RigidBodies::from_bytes(bytes);
    });
    let bytes = everything().to_bytes().unwrap();
    thrust_counting::harm(&bytes[HEAD..], 2000, 1 << 26, |body| {
        let _ = RigidBodies::from_bytes(&[&head(body), body].concat());
    });
}

#[test]
fn changed_fields_need_a_new_format() {
    let length = everything().to_bytes().unwrap().len();
    assert_eq!((FORMAT, length), (1, 86867), "raise FORMAT when fields change");
}

#[test]
fn the_version_of_the_solver_is_part_of_the_bytes() {
    let lock = include_str!("../../../../../Cargo.lock").replace('\r', "");
    assert!(lock.contains(&format!("name = \"rapier3d\"\nversion = \"{SOLVER}\"")));
}

#[test]
#[ignore = "measures"]
fn time_of_a_thousand_crates() {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    bodies.add_wall(Vec3::NEG_Y, vec3(50.0, 1.0, 50.0), 0.0);
    let cube = Shape::hull(corners(Vec3::splat(0.2))).unwrap();
    for index in 0..1000 {
        let [x, y, z] = [index % 10, index / 100, index / 10 % 10].map(|part| part as f32);
        bodies.add(&cube, body(vec3(x * 0.6, 0.5 + y * 0.6, z * 0.6), 1.0));
    }
    run(&mut bodies, 60);
    let least = |work: &mut dyn FnMut()| {
        let times = (0..50).map(|_| {
            let begun = std::time::Instant::now();
            work();
            begun.elapsed()
        });
        times.min().unwrap()
    };
    let bytes = bodies.to_bytes().unwrap();
    let keep = least(&mut || drop(bodies.to_bytes().unwrap()));
    let load = least(&mut || drop(RigidBodies::from_bytes(&bytes).unwrap()));
    let copy = least(&mut || drop(bodies.clone()));
    println!(
        "{} bytes, kept in {keep:?}, loaded in {load:?}, copied in {copy:?}",
        bytes.len()
    );
}
