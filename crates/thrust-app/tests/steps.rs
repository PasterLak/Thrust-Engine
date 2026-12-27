#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};
use thrust_app::{App, Command, Game, Next, Step, Steps, Stop};
use thrust_core::{Fnv, Random, Result};

#[derive(Default)]
struct Keys {
    run: bool,
    jump: bool,
}

impl Command for Keys {
    fn settle(&mut self) {
        self.jump = false;
    }
}

struct Runner {
    hash: Fnv,
    jumps: u32,
    last: u64,
}

impl Runner {
    fn app(rate: f32, last: u64) -> App<Self> {
        let game = Self {
            hash: Fnv::default(),
            jumps: 0,
            last,
        };
        App::new(game, Steps::new(rate).unwrap())
    }
}

impl Game for Runner {
    type Command = Keys;

    fn step(&mut self, step: Step, keys: &Keys) -> Result<Next> {
        self.jumps += u32::from(keys.jump);
        let hash = std::mem::take(&mut self.hash).write(&step.number.to_le_bytes());
        self.hash = hash.write(&[u8::from(keys.run), u8::from(keys.jump)]);
        Ok(if step.number == self.last {
            Next::End
        } else {
            Next::Go
        })
    }
}

fn hash(app: &mut App<Runner>) -> u64 {
    std::mem::take(&mut app.game.hash).finish()
}

#[test]
fn uneven_frames_and_no_frames_give_one_state() {
    let mut played = Runner::app(60.0, 999);
    assert_eq!(played.play(5000, |_, keys| keys.run = true).unwrap(), Next::End);
    assert_eq!(played.steps().done(), 1000);
    let expected = hash(&mut played);
    for seed in 0..8 {
        let mut random = Random::new(seed);
        let mut shown = Runner::app(60.0, 999);
        while shown
            .frame(random.range(0.0, 0.1), |keys| keys.run = true)
            .unwrap()
            == Next::Go
        {
            assert!((0.0..=1.0).contains(&shown.steps().part()));
        }
        assert_eq!(shown.steps().lost(), 0);
        assert_eq!(hash(&mut shown), expected);
    }
}

#[test]
fn a_press_acts_once_at_any_frame_rate() {
    for rate in [20.0, 60.0, 240.0] {
        let mut app = Runner::app(60.0, u64::MAX);
        for frame in 0..200 {
            app.frame(1.0 / rate, |keys| keys.jump |= frame % 20 == 3)
                .unwrap();
        }
        assert_eq!(app.game.jumps, 10, "{rate} frames a second");
    }
}

#[test]
fn time_that_cannot_be_caught_up_is_counted() {
    let mut steps = Steps::new(100.0).unwrap().with_most(4);
    assert_eq!(steps.advance(0.105), 0..4);
    assert_eq!((steps.lost(), steps.done()), (6, 4));
    assert!((steps.part() - 0.5).abs() < 1e-3);
    assert_eq!(steps.advance(f32::NAN), 4..4);
    assert_eq!(steps.advance(-1.0), 4..4);
    for rate in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(Steps::new(rate).unwrap_err().code, "app.rate");
    }
}

#[test]
fn a_server_keeps_its_pace_and_ends() {
    let mut app = Runner::app(200.0, 59);
    let start = Instant::now();
    app.serve(&Stop::default(), |_, keys| keys.run = true).unwrap();
    assert!(app.has_ended() && start.elapsed() > Duration::from_millis(290));
    let stop = Stop::default();
    let asked = stop.clone();
    let mut app = Runner::app(200.0, u64::MAX);
    app.serve(&stop, |number, _| {
        if number == 20 {
            asked.ask();
        }
    })
    .unwrap();
    assert_eq!(app.game.jumps, 0);
    assert!(!app.has_ended() && app.steps().done() == 20);
}
