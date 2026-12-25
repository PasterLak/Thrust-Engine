#![allow(clippy::unwrap_used)]

mod support;

use std::f32::consts::PI;
use support::{RATE, at, decibels, hiss, level, run, space, tone};
use thrust_audio::{Frame, Sound};
use thrust_core::math::{Quat, Vec3};

fn heard(stream: Box<dyn thrust_audio::Stream>, sound: Sound, turn: Quat) -> Vec<Frame> {
    let (mut space, mut mixer) = space();
    space.listener.turn = turn;
    space.stream(stream, sound).unwrap();
    run(&mut space, &mut mixer, &(), 40, |_, _| {}).split_off(20 * support::FRAME)
}

fn lag(frames: &[Frame]) -> f32 {
    let match_at = |lag: isize| -> f32 {
        (64..frames.len() - 64)
            .map(|index| frames[index][1] * frames[index.wrapping_add_signed(lag)][0])
            .sum()
    };
    let best = (-60..=60).max_by(|a, b| match_at(*a).total_cmp(&match_at(*b)));
    best.unwrap() as f32 / RATE
}

#[test]
fn the_delay_between_the_ears_follows_the_direction() {
    for degrees in [-90.0f32, -45.0, 0.0, 30.0, 60.0, 90.0] {
        let angle = degrees.to_radians();
        let sound = at(angle.sin() * 2.0, 0.0, -angle.cos() * 2.0);
        let measured = lag(&heard(tone(400.0), sound, Quat::IDENTITY));
        let low = 0.0875 / 343.0 * 3.0 * angle.sin();
        let high = 0.0875 / 343.0 * (angle.sin() + angle);
        let (from, to) = (low.min(high) - 7.5e-5, low.max(high) + 7.5e-5);
        assert!(
            (from..=to).contains(&measured),
            "{degrees}: {measured} {low} {high}"
        );
    }
}

#[test]
fn the_far_ear_loses_high_tones_and_keeps_low_ones() {
    let side = at(2.0, 0.0, 0.0);
    let difference = |frequency: f32| {
        let frames = heard(tone(frequency), side, Quat::IDENTITY);
        decibels(level(&frames, 1) / level(&frames, 0))
    };
    let (low, high) = (difference(150.0), difference(6000.0));
    assert!((0.0..1.5).contains(&low), "{low}");
    assert!((12.0..24.0).contains(&high), "{high}");
}

#[test]
fn turning_the_head_equals_moving_the_sound() {
    let turned = heard(hiss(), at(0.0, 0.0, -2.0), Quat::from_rotation_y(PI / 2.0));
    let moved = heard(hiss(), at(2.0, 0.0, 0.0), Quat::IDENTITY);
    for side in [0, 1] {
        let ratio = level(&turned, side) / level(&moved, side);
        assert!(decibels(ratio).abs() < 0.05, "{ratio}");
    }
    assert!(level(&turned, 1) > level(&turned, 0) * 1.5);
}

#[test]
fn behind_and_above_sound_different_from_ahead() {
    let measure = |x: f32, y: f32, z: f32, frequency: f32| {
        level(&heard(tone(frequency), at(x, y, z), Quat::IDENTITY), 0)
    };
    let rear = decibels(measure(0.0, 0.0, 2.0, 9000.0) / measure(0.0, 0.0, -2.0, 9000.0));
    assert!(rear < -2.5, "{rear}");
    let low = measure(0.0, -1.4, -1.4, 6000.0) / measure(0.0, 1.4, -1.4, 6000.0);
    let high = measure(0.0, -1.4, -1.4, 10600.0) / measure(0.0, 1.4, -1.4, 10600.0);
    assert!(decibels(low) < -4.0 && decibels(high) > 2.0, "{low} {high}");
}

#[test]
fn twice_the_distance_is_six_decibels() {
    let measure = |distance: f32| level(&heard(tone(300.0), at(0.0, 0.0, -distance), Quat::IDENTITY), 0);
    let step = decibels(measure(4.0) / measure(8.0));
    assert!((step - 6.02).abs() < 0.1, "{step}");
}

#[test]
fn air_takes_high_tones_over_a_long_way() {
    let measure = |frequency: f32| {
        let sound = |distance: f32| Sound {
            reach: 1e6,
            near: 50.0,
            ..at(0.0, 0.0, -distance)
        };
        let far = heard(tone(frequency), sound(400.0), Quat::IDENTITY);
        let near = heard(tone(frequency), sound(50.0), Quat::IDENTITY);
        decibels(level(&far, 0) / level(&near, 0) * 8.0)
    };
    let (low, high) = (measure(200.0), measure(6000.0));
    assert!(low > -0.5 && high < -15.0, "{low} {high}");
}

fn pitch(frames: &[Frame]) -> f32 {
    let rising = |pair: &&[Frame]| pair[0][0] <= 0.0 && pair[1][0] > 0.0;
    frames.windows(2).filter(rising).count() as f32 / (frames.len() as f32 / RATE)
}

#[test]
fn a_passing_source_changes_its_pitch() {
    let measure = |speed: f32, doppler: bool| {
        let (mut space, mut mixer) = space();
        let sound = Sound {
            reach: 1e6,
            near: 40.0,
            doppler,
            ..at(0.0, 0.0, -80.0)
        };
        let id = space.stream(tone(1000.0), sound).unwrap();
        let frames = run(&mut space, &mut mixer, &(), 90, |space, time| {
            space.sound_mut(id).unwrap().position.z = -80.0 - speed * time;
        });
        pitch(&frames[30 * support::FRAME..])
    };
    let wanted = |speed: f32| 1000.0 * (1.0 - speed / 343.0);
    for speed in [-30.0, 30.0] {
        let heard = measure(speed, true);
        assert!((heard - wanted(speed)).abs() < 3.0, "{speed}: {heard}");
    }
    assert!((measure(30.0, false) - 1000.0).abs() < 2.0);
}

#[test]
fn thunder_arrives_after_its_flash() {
    let (mut space, mut mixer) = space();
    let sound = Sound {
        reach: 1e5,
        near: 100.0,
        travels: true,
        ..at(0.0, 0.0, -343.0)
    };
    space.stream(tone(200.0), sound).unwrap();
    let frames = run(&mut space, &mut mixer, &(), 90, |_, _| {});
    let first = frames.iter().position(|frame| frame[0].abs() > 1e-3).unwrap();
    let seconds = first as f32 / RATE;
    assert!((seconds - 1.0).abs() < 0.01, "{seconds}");
}

#[test]
fn a_sound_through_the_head_stays_finite() {
    let (mut space, mut mixer) = space();
    let id = space.stream(tone(500.0), at(-1.0, 0.0, 0.0)).unwrap();
    let frames = run(&mut space, &mut mixer, &(), 60, |space, time| {
        space.sound_mut(id).unwrap().position = Vec3::X * (time * 2.0 - 1.0);
    });
    assert!(frames.iter().flatten().all(|sample| sample.abs() < 0.6));
}

#[test]
fn a_group_is_turned_down_alone_and_tells_how_loud_it_is() {
    let level_of = |group: u8, groups: [f32; thrust_audio::GROUPS]| {
        let (mut space, mut mixer) = space();
        space.groups = groups;
        let sound = Sound {
            group,
            ..at(0.0, 0.0, -2.0)
        };
        space.stream(tone(400.0), sound).unwrap();
        let frames = run(&mut space, &mut mixer, &(), 40, |_, _| {}).split_off(20 * support::FRAME);
        assert!(space.loudest(group) > 0.1 && space.loudest(7) == 0.0);
        level(&frames, 0)
    };
    let mut groups = [1.0; thrust_audio::GROUPS];
    groups[2] = 0.25;
    let (loud, quiet) = (level_of(1, groups), level_of(2, groups));
    assert!((quiet / loud - 0.25).abs() < 0.01, "{quiet} {loud}");
}
