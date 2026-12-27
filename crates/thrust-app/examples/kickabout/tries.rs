use crate::RATE;
use crate::game::{BALL, FIELD, Match, Orders, PLAYER};
use thrust_app::{App, Command, Game, Next, Step, Steps};
use thrust_core::math::{Vec2, vec2};
use thrust_core::{Error, Random, Result};

const LONGEST: u64 = 120 * RATE as u64;

pub fn player(game: &Match) -> Result<Vec2> {
    let player = game.score()?.player.now;
    let goal = vec2(FIELD.x + 1.0, 0.0);
    let left = game.balls().filter(|(ball, _)| !ball.scored);
    let near = left
        .map(|(_, spot)| spot.now)
        .min_by(|a, b| a.distance(goal).total_cmp(&b.distance(goal)));
    let Some(ball) = near else {
        return Ok(Vec2::ZERO);
    };
    let shot = (goal - ball).normalize_or_zero();
    let behind = ball - shot * (PLAYER + BALL + 0.15);
    let offset = player - ball;
    if offset.dot(shot) < 0.0 && offset.perp_dot(shot).abs() < 0.08 {
        return Ok(shot);
    }
    if offset.dot(shot) > -PLAYER && offset.length() < 1.2 {
        let aside = shot.perp() * offset.perp_dot(shot).signum();
        return Ok((-shot - aside).normalize_or_zero());
    }
    Ok(((behind - player) * 4.0).clamp_length_max(1.0))
}

fn record() -> Result<(Vec<Vec2>, u64)> {
    let (mut game, mut ways) = (Match::new()?, Vec::new());
    while !game.is_won() && (ways.len() as u64) < LONGEST {
        let walk = player(&game)?;
        let step = Step {
            number: ways.len() as u64,
            seconds: 1.0 / RATE,
        };
        ways.push(walk);
        game.step(
            step,
            &Orders {
                walk,
                ..Orders::default()
            },
        )?;
    }
    let score = game.score()?;
    println!("{} goals in {:.1} s", score.goals, score.seconds);
    if !game.is_won() {
        return Err(Error::new("kickabout.lost", "the player did not finish"));
    }
    let hash = game.hash()?;
    Ok((ways, hash))
}

fn headless(ways: &[Vec2]) -> Result<u64> {
    let mut app = App::new(Match::new()?, Steps::new(RATE)?);
    app.play(ways.len() as u64, |number, orders| {
        orders.walk = ways[number as usize]
    })?;
    app.game.hash()
}

fn uneven(ways: &[Vec2]) -> Result<u64> {
    let mut app = App::new(Match::new()?, Steps::new(RATE)?.with_most(1));
    let mut random = Random::new(3);
    while app.steps().done() < ways.len() as u64 {
        let way = ways[app.steps().done() as usize];
        app.frame(random.range(0.001, 1.0 / RATE), |orders| orders.walk = way)?;
    }
    app.game.hash()
}

fn own(ways: &[Vec2]) -> Result<u64> {
    let (mut game, mut orders) = (Match::new()?, Orders::default());
    let mut steps = Steps::new(RATE)?;
    'playing: loop {
        for number in steps.advance(1.0 / 23.0) {
            let Some(way) = ways.get(number as usize) else {
                break 'playing;
            };
            orders.walk = *way;
            let step = Step {
                number,
                seconds: steps.seconds(),
            };
            if game.step(step, &orders)? == Next::End {
                break 'playing;
            }
            orders.settle();
        }
    }
    game.hash()
}

pub fn compare() -> Result<()> {
    let (ways, expected) = record()?;
    for (name, hash) in [
        ("without a window", headless(&ways)?),
        ("uneven frames", uneven(&ways)?),
        ("a loop of its own", own(&ways)?),
    ] {
        println!("{name}: {hash:016x}");
        if hash != expected {
            return Err(Error::new("kickabout.differs", name));
        }
    }
    Ok(())
}
