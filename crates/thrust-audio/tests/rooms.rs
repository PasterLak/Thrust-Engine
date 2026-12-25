#![allow(clippy::unwrap_used)]

mod support;

use support::{
    FRAME, Knock, RATE, SECONDS, at, decibels, hall, hiss, level, run, space, steepest, tone, wall,
};
use thrust_audio::{Boxes, Frame, Material, Opening, Room, Sound, Stream, Walls};
use thrust_core::math::Vec3;

fn settled(stream: Box<dyn Stream>, sound: Sound, walls: &impl Walls) -> Vec<Frame> {
    let (mut space, mut mixer) = space();
    space.set_room(Some(Room::OUTSIDE));
    space.stream(stream, sound).unwrap();
    run(&mut space, &mut mixer, walls, 60, |_, _| {}).split_off(40 * FRAME)
}

#[test]
fn a_wall_makes_a_sound_quieter_and_duller() {
    let bricks = Boxes::new(vec![wall(
        [-50.0, -50.0, -2.1],
        [50.0, 50.0, -2.0],
        Material::BRICK,
    )]);
    let sound = at(0.0, 0.0, -4.0);
    let loss = |frequency: f32| {
        let open = level(&settled(tone(frequency), sound, &()), 0);
        decibels(level(&settled(tone(frequency), sound, &bricks), 0) / open)
    };
    let (low, middle, high) = (loss(80.0), loss(500.0), loss(2000.0));
    assert!((low + 23.1).abs() < 1.0, "{low}");
    assert!(middle < low - 6.0 && high < middle - 15.0, "{middle} {high}");
}

#[test]
fn two_walls_take_more_than_one() {
    let plate = |z: f32| wall([-50.0, -50.0, z - 0.1], [50.0, 50.0, z], Material::WOOD);
    let sound = at(0.0, 0.0, -8.0);
    let one = level(&settled(tone(80.0), sound, &Boxes::new(vec![plate(-2.0)])), 0);
    let walls = Boxes::new(vec![plate(-2.0), plate(-5.0)]);
    let two = level(&settled(tone(80.0), sound, &walls), 0);
    let loss = decibels(two / one);
    assert!((loss + 14.9).abs() < 1.0, "{loss}");
}

fn wall_with_a_door() -> Boxes {
    Boxes::new(vec![
        wall([-50.0, -50.0, -2.1], [3.0, 50.0, -2.0], Material::STONE),
        wall([4.0, -50.0, -2.1], [50.0, 50.0, -2.0], Material::STONE),
    ])
}

#[test]
fn a_hidden_sound_is_heard_from_the_open_door() {
    let walls = wall_with_a_door();
    let measure = |open: f32| {
        let (mut space, mut mixer) = space();
        space.set_room(Some(Room::OUTSIDE));
        space.set_openings(&[Opening {
            position: Vec3::new(3.5, 0.0, -2.05),
            open,
        }]);
        space.stream(hiss(), at(-2.0, 0.0, -4.0)).unwrap();
        let frames = run(&mut space, &mut mixer, &walls, 60, |_, _| {});
        [0, 1].map(|side| level(&frames[40 * FRAME..], side))
    };
    let [left, right] = measure(1.0);
    let [shut_left, shut_right] = measure(0.0);
    assert!(right > left * 1.3, "{left} {right}");
    assert!(shut_left >= shut_right, "{shut_left} {shut_right}");
    assert!(right > shut_right * 3.0, "{right} {shut_right}");
}

#[test]
fn a_sound_finds_its_way_through_two_doors() {
    let walls = Boxes::new(vec![
        wall([-50.0, -50.0, -2.1], [3.0, 50.0, -2.0], Material::STONE),
        wall([4.0, -50.0, -2.1], [50.0, 50.0, -2.0], Material::STONE),
        wall([-50.0, -50.0, -6.1], [-4.0, 50.0, -6.0], Material::STONE),
        wall([-3.0, -50.0, -6.1], [50.0, 50.0, -6.0], Material::STONE),
    ]);
    let measure = |second: f32| {
        let (mut space, mut mixer) = space();
        space.set_room(Some(Room::OUTSIDE));
        let door = |x: f32, z: f32, open: f32| Opening {
            position: Vec3::new(x, 0.0, z),
            open,
        };
        space.set_openings(&[door(3.5, -2.05, 1.0), door(-3.5, -6.05, second)]);
        space.stream(hiss(), at(0.0, 0.0, -9.0)).unwrap();
        let frames = run(&mut space, &mut mixer, &walls, 60, |_, _| {});
        [0, 1].map(|side| level(&frames[40 * FRAME..], side))
    };
    let ([left, right], [_, shut]) = (measure(1.0), measure(0.0));
    assert!(right > left * 1.2 && right > shut * 2.0, "{left} {right} {shut}");
}

#[test]
fn walking_behind_a_wall_is_smooth() {
    let bricks = Boxes::new(vec![wall(
        [0.0, -50.0, -2.1],
        [50.0, 50.0, -2.0],
        Material::BRICK,
    )]);
    let (mut space, mut mixer) = space();
    space.set_room(Some(Room::OUTSIDE));
    let id = space.stream(tone(300.0), at(-3.0, 0.0, -4.0)).unwrap();
    let frames = run(&mut space, &mut mixer, &bricks, 120, |space, time| {
        space.sound_mut(id).unwrap().position.x = -3.0 + time * 3.0;
    });
    let (early, late) = (level(&frames[..FRAME * 20], 0), level(&frames[FRAME * 110..], 0));
    assert!(late < early * 0.2, "{early} {late}");
    assert!(steepest(&frames[FRAME..]) < 5e-4);
}

fn response(room: Option<Room>, walls: &impl Walls, seconds: f32) -> Vec<f32> {
    let (mut space, mut mixer) = space();
    space.set_room(room);
    run(&mut space, &mut mixer, walls, 120, |_, _| {});
    space.stream(Box::new(Knock(false)), at(0.0, 0.0, -1.0)).unwrap();
    let frames = run(
        &mut space,
        &mut mixer,
        walls,
        (seconds / SECONDS) as usize,
        |_, _| {},
    );
    frames.iter().map(|frame| frame[0]).collect()
}

fn decay(response: &[f32]) -> f32 {
    let mut energy: Vec<f32> = response.iter().map(|sample| sample * sample).collect();
    energy[..RATE as usize / 20].fill(0.0);
    let mut sum = 0.0;
    for value in energy.iter_mut().rev() {
        sum += *value;
        *value = sum;
    }
    let below = |level: f32| energy.iter().position(|value| *value < sum * level).unwrap() as f32;
    (below(10f32.powf(-3.5)) - below(10f32.powf(-0.5))) / RATE * 2.0
}

#[test]
fn echo_fades_in_the_wanted_time() {
    for seconds in [0.3, 0.8, 2.0, 5.0] {
        let room = Room {
            decay: [seconds; 2],
            wet: 0.5,
            size: 5.0,
        };
        let measured = decay(&response(Some(room), &(), seconds * 1.5));
        assert!((measured / seconds - 1.0).abs() < 0.08, "{seconds}: {measured}");
    }
}

#[test]
fn rays_measure_a_room_close_to_its_formula() {
    for (size, material) in [
        (Vec3::new(5.0, 2.6, 4.0), Material::PLASTER),
        (Vec3::new(12.0, 5.0, 9.0), Material::BRICK),
        (Vec3::new(24.0, 12.0, 24.0), Material::WOOD),
    ] {
        let walls = hall(size, material);
        let (mut space, mut mixer) = space();
        run(&mut space, &mut mixer, &walls, 2, |_, _| {});
        let (found, wanted) = (space.room(), Room::shoebox(size, material));
        for band in [0, 1] {
            let ratio = found.decay[band] / wanted.decay[band];
            assert!((0.7..1.4).contains(&ratio), "{size}: {found:?} {wanted:?}");
        }
        let [low, high] = found.decay;
        let measured = decay(&response(None, &walls, low.max(high) * 1.5));
        let range = low.min(high) * 0.85..low.max(high) * 1.15;
        assert!(range.contains(&measured), "{measured} {found:?}");
    }
}

#[test]
fn outdoors_has_no_echo() {
    let ground = Boxes::new(vec![wall(
        [-500.0, -3.0, -500.0],
        [500.0, -1.7, 500.0],
        Material::STONE,
    )]);
    let outside = response(None, &ground, 1.0);
    let inside = response(None, &hall(Vec3::splat(6.0), Material::STONE), 1.0);
    let tail = |response: &[f32]| {
        let late = &response[RATE as usize / 10..];
        late.iter().map(|sample| sample * sample).sum::<f32>()
    };
    assert!(tail(&inside) > 1e-3 && tail(&outside) < tail(&inside) * 1e-5);
}

#[test]
fn near_walls_answer_first() {
    let walls = hall(Vec3::splat(8.0), Material::STONE);
    let room = Room {
        wet: 0.0,
        ..Room::shoebox(Vec3::splat(8.0), Material::STONE)
    };
    let response = response(Some(room), &walls, 0.5);
    let start = response.iter().position(|sample| sample.abs() > 0.05).unwrap();
    let after = start + RATE as usize / 100;
    let echo = after
        + response[after..]
            .iter()
            .position(|sample| sample.abs() > 0.005)
            .unwrap();
    let seconds = (echo - start) as f32 / RATE;
    assert!((seconds - 8.0 / 343.0).abs() < 0.003, "{seconds}");
}

#[test]
fn walking_from_a_cellar_to_a_field_is_smooth() {
    let (mut space, mut mixer) = space();
    space.stream(tone(300.0), at(0.0, 0.0, -1.0)).unwrap();
    let frames = run(&mut space, &mut mixer, &(), 240, |space, time| {
        let inside = ((time * 1.5) as usize).is_multiple_of(2);
        let hall = Room::shoebox(Vec3::splat(9.0), Material::BRICK);
        space.set_room(Some(if inside { hall } else { Room::OUTSIDE }));
    });
    assert!(
        steepest(&frames[FRAME..]) < 2e-3,
        "{}",
        steepest(&frames[FRAME..])
    );
}
