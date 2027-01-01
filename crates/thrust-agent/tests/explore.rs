#![allow(clippy::unwrap_used)]

mod common;

use common::{Bench, Game, Health, Player, Position, Steer, setup};
use serde_json::json;
use thrust_agent::{Report, Scenario, Search};
use thrust_core::Random;
use thrust_core::math::Vec3;
use thrust_ecs::{Query, With, World};

fn wander(random: &mut Random, _world: &World) -> Steer {
    Steer {
        x: random.range(-0.1, 0.2),
        fail: false,
    }
}

fn player(world: &mut World, change: impl Fn(&mut Position)) {
    let mut query = world.query::<&mut Position, With<Player>>().unwrap();
    query.on(world).unwrap().each(change);
}

fn breaks_armor(world: &mut World) {
    let mut far = false;
    player_x(world, &mut far);
    let mut query = world.query::<&mut Health, ()>().unwrap();
    let mut lives: Query<'_, &mut Health> = query.on(world).unwrap();
    lives.each(|health| health.armor = if far { f32::NAN } else { health.armor });
}

fn player_x(world: &mut World, far: &mut bool) {
    let mut query = world.query::<&Position, With<Player>>().unwrap();
    *far = query.on(world).unwrap().iter().any(|position| position.0.x > 3.0);
}

fn throws_far(world: &mut World) {
    player(world, |position| {
        if position.0.x > 3.0 {
            position.0.x = 1000.0;
        }
    });
}

fn explored(name: &str, plant: Option<fn(&mut World)>, search: &Search<'_>) -> Result<(), Report> {
    let mut game = Game::new();
    game.plant = plant;
    Scenario::run("find", setup(name), game, |play| {
        play.explore(search, wander).map(drop)
    })
}

#[test]
fn planted_faults_are_found_and_replay() {
    let area = Some([Vec3::splat(-100.0), Vec3::splat(100.0)]);
    let moves = ["Player.Position.x"];
    let whole = Search {
        steps: 900,
        area,
        moves: &moves,
        patience: 100,
        ..Search::default()
    };
    let still = Search { area: None, ..whole };
    for (name, plant, search, code, word) in [
        (
            "numbers",
            breaks_armor as fn(&mut World),
            &whole,
            "explore.invalid_number",
            "Health.armor of ",
        ),
        ("lost", throws_far, &whole, "explore.lost", "0v0 left the area"),
        (
            "stuck",
            throws_far,
            &still,
            "explore.stuck",
            "Player.Position.x stays 1000",
        ),
    ] {
        let report = explored(name, Some(plant), search).unwrap_err();
        assert_eq!(report.error.code, code);
        assert!(report.error.message.contains(word), "{report}");
        let mut later = Bench::new(name);
        later.game.plant = Some(plant);
        let replay = later.ok(json!({"do": "state", "action": "replay", "name": "scenario-find"}));
        assert_eq!(
            (&replay["same"], &replay["step"]),
            (&json!(true), &json!(report.step))
        );
    }
    explored("sound", None, &whole).unwrap();
}

#[test]
fn an_exploration_ends_when_the_game_is_over() {
    Scenario::run("over", setup("over"), Game::new(), |play| {
        let search = Search {
            over: &["Score.points = 2"],
            ..Search::default()
        };
        assert_eq!(play.explore(&search, wander)?, 100);
        assert_eq!(play.step(), 100);
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(setup("over").folder);
    let _ = std::fs::remove_dir_all(setup("sound").folder);
}
