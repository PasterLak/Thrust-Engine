#![allow(clippy::unwrap_used)]

mod support;

use support::{FRAME, RATE, SECONDS, at, clip, decibels, hall, level, run, space, steepest, tone, wall};
use thrust_audio::{Boxes, Limits, Material, Opening, Room, Sound, Source, Space};
use thrust_core::math::{I64Vec3, Quat, Vec3};
use thrust_core::world::Shift;

#[test]
fn a_shaken_head_and_flying_sources_never_click() {
    let (mut space, mut mixer) = space();
    space.set_room(Some(Room::shoebox(Vec3::splat(6.0), Material::PLASTER)));
    let ids = [0.0, 2.0, 4.0].map(|angle| {
        let sound = Sound {
            loudness: 0.4,
            ..at(f32::cos(angle), 0.0, f32::sin(angle))
        };
        (angle, space.stream(tone(300.0), sound).unwrap())
    });
    let frames = run(&mut space, &mut mixer, &(), 300, |space, time| {
        let shake = (time * 12.0).sin() * 1.5;
        space.listener.turn = Quat::from_rotation_y(shake) * Quat::from_rotation_x(shake * 0.4);
        space.listener.position = Vec3::X * (time * 5.0).sin();
        for (angle, id) in ids {
            let angle = angle + time * 9.0;
            let place = Vec3::new(angle.cos(), angle.sin() * 0.6, angle.sin()) * 3.0;
            space.sound_mut(id).unwrap().position = place;
        }
    });
    let jump = steepest(&frames[FRAME..]);
    assert!(jump < 4e-3, "{jump}");
}

#[test]
fn a_teleport_and_a_stop_never_click() {
    let (mut space, mut mixer) = space();
    let id = space.stream(tone(200.0), at(1.0, 0.0, 0.0)).unwrap();
    let frames = run(&mut space, &mut mixer, &(), 40, |space, time| {
        if time > 0.3 {
            space.listener.turn = Quat::from_rotation_y(3.1);
            space.listener.position = Vec3::new(1.0, 0.0, 2.0);
        }
        if time > 0.5 {
            space.stop(id);
        }
    });
    let jump = steepest(&frames[FRAME..]);
    assert!(jump < 4e-3, "{jump}");
    assert_eq!(level(&frames[39 * FRAME..], 0), 0.0);
    assert!(!space.playing(id) && space.sound_mut(id).is_none());
}

#[test]
fn a_shift_of_the_origin_is_not_audible() {
    let render = |shifted: bool| {
        let offset = Vec3::new(1000.0, 0.0, 0.0);
        let mut walls = Boxes::new(vec![
            wall([999.0, -5.0, -3.1], [1003.0, 5.0, -3.0], Material::WOOD),
            wall([990.0, -6.0, -9.0], [1010.0, -5.0, 9.0], Material::STONE),
        ]);
        let (mut space, mut mixer) = space();
        space.listener.position = offset;
        space.set_openings(&[Opening {
            position: offset + Vec3::new(4.0, 0.0, -3.05),
            open: 1.0,
        }]);
        let sound = Sound {
            position: offset + Vec3::new(0.0, 0.0, -5.0),
            ..Sound::default()
        };
        let id = space.stream(tone(300.0), sound).unwrap();
        run(&mut space, &mut mixer, &(), 1, |_, _| {});
        let mut all = vec![[0.0; 2]; 60 * FRAME];
        for (index, part) in all.chunks_mut(FRAME).enumerate() {
            space.listener.position.x += 0.0625;
            space.sound_mut(id).unwrap().position.y += 0.03125;
            if shifted && index % 7 == 3 {
                let shift = Shift(I64Vec3::new(1, 0, -2) * if index % 2 == 0 { 1 } else { -1 });
                space.shift(shift);
                walls.shift(shift);
            }
            space.update(SECONDS, &walls);
            mixer.fill(part, RATE);
        }
        all
    };
    let (still, moved) = (render(false), render(true));
    let worst = still.iter().flatten().zip(moved.iter().flatten());
    let worst = worst.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 2e-4 && level(&still, 0) > 1e-3, "{worst}");
}

#[test]
fn only_the_loudest_sounds_take_a_voice() {
    let limits = Limits {
        sounds: 64,
        voices: 8,
        rays: 32,
    };
    let (mut space, mut mixer) = Space::new(limits);
    for index in 0..64 {
        let distance = 2.0 + index as f32;
        space.stream(tone(200.0), at(0.0, 0.0, -distance)).unwrap();
    }
    assert!(space.stream(tone(200.0), at(0.0, 0.0, 0.0)).is_none());
    let frames = run(&mut space, &mut mixer, &(), 40, |space, time| {
        space.listener.position.z = -time * 90.0;
    });
    assert_eq!(space.heard(), 8);
    let jump = steepest(&frames[FRAME..]);
    assert!(jump < 1e-2, "{jump}");
}

#[test]
fn a_silenced_clip_returns_at_the_right_place() {
    let sweep: Vec<_> = (0..4 * 48000)
        .map(|index| {
            let time = index as f32 / RATE;
            [(time * (200.0 + 100.0 * time) * std::f32::consts::TAU).sin() * 0.5; 2]
        })
        .collect();
    let sweep = clip("sweep", &sweep);
    let render = |hidden: bool| {
        let (mut space, mut mixer) = Space::new(Limits {
            sounds: 4,
            voices: 1,
            rays: 16,
        });
        space.play(&sweep, at(0.0, 0.0, -2.0)).unwrap();
        let mut louder = None;
        run(&mut space, &mut mixer, &(), 180, |space, time| {
            if hidden && time > 0.5 && louder.is_none() {
                louder = space.stream(tone(100.0), at(0.0, 0.0, -1.0));
            }
            if time > 2.0
                && let Some(id) = louder
            {
                space.stop(id);
            }
        })
    };
    let (whole, hidden) = (render(false), render(true));
    let from = 150 * FRAME;
    let difference: Vec<_> = whole[from..]
        .iter()
        .zip(&hidden[from..])
        .map(|(a, b)| [a[0] - b[0], a[1] - b[1]])
        .collect();
    let left = decibels(level(&difference, 0) / level(&whole[from..], 0));
    assert!(left < -40.0, "{left}");
    assert!(steepest(&hidden[FRAME..]) < 0.02);
}

#[test]
fn finished_clips_free_their_place() {
    let short = clip("short", &[[0.3; 2]; 2400]);
    let (mut space, mut mixer) = Space::new(Limits {
        sounds: 2,
        voices: 2,
        rays: 16,
    });
    let walls = hall(Vec3::splat(5.0), Material::WOOD);
    let mut played = 0;
    run(&mut space, &mut mixer, &walls, 120, |space, _| {
        played += usize::from(space.play(&short, at(0.0, 0.0, -1.0)).is_some());
    });
    assert!(played > 20, "{played}");
    assert!(std::sync::Arc::strong_count(&short) <= 3);
}

#[test]
fn a_loop_goes_on_without_a_seam() {
    let period = 48000 / 200;
    let wave: Vec<_> = (0..period * 5)
        .map(|index| [(index as f32 / period as f32 * std::f32::consts::TAU).sin() * 0.5; 2])
        .collect();
    let wave = clip("loop", &wave);
    let (mut space, mut mixer) = space();
    let sound = Sound {
        looped: true,
        pace: 1.37,
        ..at(0.0, 0.0, -1.0)
    };
    space.play(&wave, sound).unwrap();
    let frames = run(&mut space, &mut mixer, &(), 60, |_, _| {});
    assert!(steepest(&frames[FRAME..]) < 2e-3);
    assert!(level(&frames[50 * FRAME..], 0) > 0.2);
}

struct Steady;

impl Source for Steady {
    fn fill(&mut self, frames: &mut [thrust_audio::Frame], _: f32) {
        frames.fill([0.25, -0.5]);
    }
}

#[test]
fn an_older_mixer_plays_unchanged_below() {
    fn shareable<T: Send + Sync>(_: &T) {}
    let (mut space, mixer) = space();
    shareable(&space);
    let mut mixer = mixer.under(Steady);
    let frames = run(&mut space, &mut mixer, &(), 4, |_, _| {});
    assert!(frames.iter().all(|frame| *frame == [0.25, -0.5]));
}
