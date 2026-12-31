use super::*;
use crate::Input;
use winit::event::TouchPhase::{Ended, Moved, Started};

const SIZE: [f32; 2] = [1000.0, 500.0];
const FRAME: f32 = 1.0 / 60.0;

#[derive(Default)]
struct Hand {
    input: Input,
    gestures: Gestures,
}

impl Hand {
    fn frame(&mut self, fingers: &[(u64, winit::event::TouchPhase, [f32; 2])]) -> Vec<Gesture> {
        for (id, phase, [x, y]) in fingers {
            self.input.touch(*id, *phase, [x / SIZE[0], y / SIZE[1]]);
        }
        self.gestures
            .update(self.input.touches.iter().copied(), SIZE, FRAME);
        self.input.end_frame();
        self.gestures.found().collect()
    }

    fn tap(&mut self, at: [f32; 2]) -> Vec<Gesture> {
        assert!(self.frame(&[(1, Started, at)]).is_empty());
        self.frame(&[(1, Ended, at)])
    }

    fn wait(&mut self, frames: usize) -> Vec<Gesture> {
        (0..frames).flat_map(|_| self.frame(&[])).collect()
    }
}

fn count(found: &[Gesture]) -> u32 {
    match found {
        [Gesture::Tap { count, .. }] => *count,
        _ => 0,
    }
}

#[test]
fn quick_taps_beside_each_other_are_counted() {
    let mut hand = Hand::default();
    assert_eq!(count(&hand.tap([100.0, 100.0])), 1);
    hand.wait(5);
    assert_eq!(count(&hand.tap([110.0, 105.0])), 2);
    hand.wait(5);
    assert_eq!(count(&hand.tap([400.0, 100.0])), 1);
    hand.wait(30);
    assert_eq!(count(&hand.tap([400.0, 100.0])), 1);
}

#[test]
fn a_tap_within_one_frame_counts() {
    let mut hand = Hand::default();
    let at = [100.0, 100.0];
    assert_eq!(count(&hand.frame(&[(1, Started, at), (1, Ended, at)])), 1);
    assert_eq!(hand.gestures.phase, Phase::Idle);
}

#[test]
fn a_still_finger_holds_once_and_can_drag_after() {
    let mut hand = Hand::default();
    hand.frame(&[(1, Started, [100.0, 100.0])]);
    let held = hand.wait(60);
    assert!(matches!(held[..], [Gesture::Hold { .. }]));
    assert!(hand.gestures.drag().is_none());
    hand.frame(&[(1, Moved, [200.0, 100.0])]);
    assert!(hand.gestures.drag().is_some_and(|drag| drag.held));
    assert!(hand.frame(&[(1, Ended, [200.0, 100.0])]).is_empty());
}

#[test]
fn a_drag_loses_no_way_and_a_quick_one_is_a_swipe() {
    let mut hand = Hand::default();
    hand.frame(&[(1, Started, [500.0, 250.0])]);
    let mut moved = 0.0;
    for step in 1..=10 {
        let at = [500.0 - 12.0 * step as f32, 250.0];
        assert!(hand.frame(&[(1, Moved, at)]).is_empty());
        moved += hand.gestures.drag().map_or(0.0, |drag| drag.moved[0]);
    }
    assert!((moved * SIZE[0] + 120.0).abs() < 0.1, "{moved}");
    let found = hand.frame(&[(1, Ended, [380.0, 250.0])]);
    let [Gesture::Swipe { side, speed, start }] = found[..] else {
        panic!("{found:?}");
    };
    assert_eq!((side, start), (Side::Left, [0.5, 0.5]));
    assert!((300.0..900.0).contains(&speed), "{speed}");
}

#[test]
fn a_finger_that_stops_before_it_leaves_does_not_swipe() {
    let mut hand = Hand::default();
    hand.frame(&[(1, Started, [100.0, 100.0])]);
    hand.frame(&[(1, Moved, [100.0, 200.0])]);
    hand.wait(20);
    assert!(hand.frame(&[(1, Ended, [100.0, 200.0])]).is_empty());
}

#[test]
fn every_way_has_its_side() {
    let ways = [
        ([150.0, 0.0], Side::Right),
        ([-150.0, 20.0], Side::Left),
        ([10.0, 150.0], Side::Down),
        ([0.0, -150.0], Side::Up),
    ];
    for ([x, y], wanted) in ways {
        let mut hand = Hand::default();
        hand.frame(&[(1, Started, [500.0, 250.0])]);
        hand.frame(&[(1, Moved, [500.0 + x, 250.0 + y])]);
        let found = hand.frame(&[(1, Ended, [500.0 + x, 250.0 + y])]);
        assert!(matches!(found[..], [Gesture::Swipe { side, .. }] if side == wanted));
    }
}

#[test]
fn two_fingers_move_zoom_and_turn() {
    let mut hand = Hand::default();
    hand.frame(&[(1, Started, [400.0, 250.0]), (2, Started, [500.0, 250.0])]);
    assert!(hand.gestures.pair().is_some_and(|pair| pair.zoom == 1.0));
    hand.frame(&[(1, Moved, [350.0, 250.0]), (2, Moved, [550.0, 250.0])]);
    let wider = hand.gestures.pair().map_or(0.0, |pair| pair.zoom);
    assert!((wider - 2.0).abs() < 0.001, "{wider}");
    hand.frame(&[(1, Moved, [450.0, 150.0]), (2, Moved, [450.0, 350.0])]);
    let turn = hand.gestures.pair().map_or(0.0, |pair| pair.turn);
    assert!((turn - std::f32::consts::FRAC_PI_2).abs() < 0.001, "{turn}");
    hand.frame(&[(1, Moved, [460.0, 170.0]), (2, Moved, [460.0, 370.0])]);
    let moved = hand.gestures.pair().map_or([0.0; 2], |pair| pair.moved);
    assert!((moved[0] - 0.01).abs() < 1e-4 && (moved[1] - 0.04).abs() < 1e-4);
}

#[test]
fn the_finger_that_stays_goes_on_without_a_jump_or_a_swipe() {
    for (gone, stays) in [(1, 2), (2, 1)] {
        let mut hand = Hand::default();
        hand.frame(&[(1, Started, [400.0, 250.0]), (2, Started, [500.0, 250.0])]);
        let left = if gone == 1 { 400.0 } else { 500.0 };
        assert!(hand.frame(&[(gone, Ended, [left, 250.0])]).is_empty());
        let place = 900.0 - left;
        hand.frame(&[(stays, Moved, [place + 30.0, 250.0])]);
        let moved = hand.gestures.drag().map_or(0.0, |drag| drag.moved[0]);
        assert!((moved - 0.03).abs() < 1e-4, "{moved}");
        assert!(hand.frame(&[(stays, Ended, [place + 30.0, 250.0])]).is_empty());
        hand.wait(2);
        assert_eq!(count(&hand.tap([100.0, 100.0])), 1);
    }
}

#[test]
fn fingers_that_vanish_leave_nothing_behind() {
    let mut hand = Hand::default();
    hand.frame(&[(1, Started, [400.0, 250.0])]);
    hand.input.release_all();
    assert!(hand.frame(&[]).is_empty());
    assert_eq!(hand.gestures.phase, Phase::Idle);
    assert_eq!(count(&hand.tap([100.0, 100.0])), 1);
}
