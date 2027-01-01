#![allow(clippy::unwrap_used)]

mod common;

use common::{Bench, Game, Steer, setup};
use serde_json::json;
use std::path::{Path, PathBuf};
use thrust_agent::{Report, Scenario, Setup};
use thrust_core::Result;

const RIGHT: Steer = Steer { x: 0.5, fail: false };

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> (Self, Setup) {
        let setup = setup(name);
        (Self(setup.folder.clone()), setup)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn failed(name: &str, setup: Setup, play: impl FnOnce(&mut Scenario<Game>) -> Result<()>) -> Report {
    Scenario::run(name, setup, Game::new(), play).unwrap_err()
}

#[test]
fn a_scenario_that_holds_leaves_no_files() {
    let (place, setup) = Place::new("good");
    Scenario::run("good", setup, Game::new(), |play| {
        play.expect(&["Player.Position.x = 0", "count(Health) = 6"])?;
        let ran = play.until(&RIGHT, &["distance(Player, Door) < 2"], 60)?;
        assert_eq!((ran, play.step()), (17, 17));
        play.hold(&Steer::default(), 40)?;
        play.expect(&["Player.Position.x = 8.5"])?;
        play.ask(&json!({"do": "change", "entity": "Player", "set": {"Position": [1, 0, 0]}}))?;
        play.expect(&["Player.Position.x = 1"])?;
        play.expect(&["Score.points = 1"])
    })
    .unwrap();
    assert_eq!(std::fs::read_dir(&place.0).unwrap().count(), 0);
}

#[test]
fn a_failure_tells_what_was_found_and_keeps_evidence_that_replays() {
    let (place, setup) = Place::new("bad");
    let report = failed("bad", setup, |play| {
        play.until(&RIGHT, &["Player.Position.x > 3", "Score.points = 1"], 10)
            .map(drop)
    });
    let text = format!("{report:?}");
    assert!(text.contains("expected Score.points = 1, found 0"), "{text}");
    assert!(!text.contains("Player.Position.x"), "{text}");
    assert_eq!((report.step, report.error.code), (10, "scenario.not_reached"));
    for kind in ["recording", "state", "picture"] {
        let file = Path::new(report.file(kind).unwrap());
        assert!(file.is_absolute() && file.exists() && text.contains(report.file(kind).unwrap()));
    }
    let mut later = Bench::new("bad");
    let replay = later.ok(json!({"do": "state", "action": "replay", "name": "scenario-bad"}));
    assert_eq!((&replay["same"], &replay["steps"]), (&json!(true), &json!(10)));
    later.ok(json!({"do": "state", "action": "load", "name": "scenario-bad"}));
    assert_eq!(later.game.player_x(), 5.0);
    drop(place);
}

#[test]
fn failed_steps_and_panics_are_in_the_recording() {
    let (_place, setup) = Place::new("broken");
    let report = failed("step", setup, |play| {
        play.hold(&RIGHT, 3)?;
        play.hold(&Steer { x: 0.0, fail: true }, 1)
    });
    assert_eq!((report.step, report.error.code), (4, "game.failed"));
    let mut later = Bench::new("broken");
    let replay = later.ok(json!({"do": "state", "action": "replay", "name": "scenario-step"}));
    assert_eq!(replay["error"]["code"], "game.failed");

    let report = failed("panic", common::setup("broken"), |play| {
        play.hold(&RIGHT, 3)?;
        assert!(play.step() > 5, "too early");
        Ok(())
    });
    assert_eq!((report.error.code, report.step), ("scenario.panicked", 3));
    assert!(report.error.message.contains("too early"));
    assert!(report.file("recording").is_some());

    let mut game = Game::new();
    game.fuse = Some(5);
    let report = Scenario::run("crash", common::setup("broken"), game, |play| {
        play.hold(&RIGHT, 9)
    })
    .unwrap_err();
    assert_eq!((report.error.code, report.step), ("scenario.panicked", 4));
    later.game.fuse = Some(5);
    let replay = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        later.ok(json!({"do": "state", "action": "replay", "name": "scenario-crash"}))
    }));
    assert!(replay.is_err());
}

#[test]
fn pictures_are_compared_with_kept_ones() {
    let (place, setup) = Place::new("looks");
    let kept = place.0.join("kept.png");
    let report = failed("first", setup, |play| play.looks_like(&kept, 0.0));
    assert_eq!(report.error.code, "scenario.no_kept_picture");
    std::fs::copy(place.0.join("scenario-first-kept.png"), &kept).unwrap();
    let again = || common::setup("looks");
    Scenario::run("same", again(), Game::new(), |play| play.looks_like(&kept, 0.0)).unwrap();
    let report = failed("moved", again(), |play| {
        play.hold(&Steer { x: 40.0, fail: false }, 2)?;
        play.looks_like(&kept, 0.01)
    });
    assert_eq!(report.error.code, "scenario.looks_different");
    assert!(report.to_json()["picture"].is_string());
}
