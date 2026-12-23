use std::hint::black_box;
use std::time::{Duration, Instant};
use thrust_agent::{Agent, Project, Session, Setup};
use thrust_core::Result;
use thrust_core::math::Vec3;
use thrust_ecs::{Component, World};
use thrust_reflect::{Value, reflect};

const ENTITIES: u32 = 100_000;
const FRAMES: u32 = 100_000;
const ROUNDS: usize = 15;

struct Position(Vec3);
reflect!(struct Position(value));
impl Component for Position {}

struct Health {
    points: u32,
    armor: f32,
}
reflect!(struct Health { points, armor });
impl Component for Health {}

#[derive(Default)]
struct Nothing;
reflect!(struct Nothing);

struct Field(World);

impl Project for Field {
    type Input = Nothing;

    fn world(&mut self) -> &mut World {
        &mut self.0
    }

    fn step(&mut self, _: &Nothing) -> Result<()> {
        Ok(())
    }
}

fn setup() -> Setup {
    Setup::new("measure")
        .component::<Position>()
        .component::<Health>()
}

fn median(mut act: impl FnMut()) -> f64 {
    let mut times: Vec<_> = (0..ROUNDS)
        .map(|_| {
            let begun = Instant::now();
            act();
            begun.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_unstable_by(f64::total_cmp);
    times[ROUNDS / 2]
}

fn main() -> Result<()> {
    let mut field = Field(World::default());
    field.0.spawn_batch((0..ENTITIES).map(|index| {
        let health = Health {
            points: index,
            armor: 0.5,
        };
        (Position(Vec3::splat(index as f32 * 0.1)), health)
    }))?;
    let endpoint = std::env::temp_dir().join(format!("thrust-measure-{}.json", std::process::id()));
    let mut agent = Agent::start_at(setup(), &endpoint)?;
    let idle = median(|| {
        for _ in 0..FRAMES {
            black_box(agent.frame(&mut field, &Nothing, Duration::ZERO));
        }
    });
    println!("idle frame: {:.1} ns", idle * 1e6 / f64::from(FRAMES));

    let codecs = setup().registry;
    let saved = field.0.save(codecs.codecs())?;
    println!("{ENTITIES} entities, {} bytes saved", saved.len());
    let mut outcome = Ok(());
    let save = median(|| outcome = field.0.save(codecs.codecs()).map(|bytes| drop(black_box(bytes))));
    outcome.clone()?;
    let load = median(|| outcome = field.0.load(codecs.codecs(), &saved));
    outcome.clone()?;
    let hash = median(|| {
        outcome = field.0.state_hash(codecs.codecs()).map(|hash| {
            black_box(hash);
        })
    });
    outcome?;
    println!("save {save:.2} ms, load {load:.2} ms, hash {hash:.2} ms");

    let mut session = Session::new(setup());
    let request = r#"{"do": "query", "with": ["Position"], "where": "Health.points < 50"}"#;
    let request: Value = request
        .parse()
        .map_err(thrust_core::Error::wrap("measure", "request"))?;
    let query = median(|| drop(black_box(session.answer(&mut field, &request))));
    println!("filtered query {query:.2} ms");
    Ok(())
}
