use crate::condition::Condition;
use crate::numbers::each_broken;
use crate::project::Project;
use crate::scenario::Scenario;
use crate::scene::Scene;
use serde_json::Value;
use thrust_core::math::Vec3;
use thrust_core::{Error, Random, Result};
use thrust_ecs::World;

pub struct Search<'a> {
    pub seed: u64,
    pub steps: u64,
    pub hold: u64,
    pub every: u64,
    pub area: Option<[Vec3; 2]>,
    pub moves: &'a [&'a str],
    pub patience: u64,
    pub over: &'a [&'a str],
}

impl Default for Search<'_> {
    fn default() -> Self {
        Self {
            seed: 1,
            steps: 3600,
            hold: 30,
            every: 16,
            area: None,
            moves: &[],
            patience: 600,
            over: &[],
        }
    }
}

struct Watched<'a> {
    path: &'a str,
    value: Value,
    since: u64,
}

fn check_numbers(scene: &Scene<'_>) -> Result<()> {
    each_broken(scene, |owner, path| {
        let owner = owner.map_or("the world".into(), |entity| format!("{entity:?}"));
        Err(Error::new(
            "explore.invalid_number",
            format_args!("{path} of {owner} is not a finite number"),
        ))
    })
}

fn check_area(scene: &Scene<'_>, [low, high]: [Vec3; 2]) -> Result<()> {
    for entity in scene.world.entities() {
        let Some(bounds) = scene.setup.bounds_of(scene.world, entity) else {
            continue;
        };
        let center = bounds.center;
        if !(center.cmpge(low).all() && center.cmple(high).all()) {
            return Err(Error::new(
                "explore.lost",
                format_args!("{entity:?} left the area, it is at {center}"),
            ));
        }
    }
    Ok(())
}

fn check_moves(scene: &Scene<'_>, watched: &mut [Watched<'_>], step: u64, patience: u64) -> Result<()> {
    for watched in watched {
        let value = value_at(scene, watched.path)?;
        if value != watched.value {
            (watched.value, watched.since) = (value, step);
        } else if step - watched.since >= patience {
            return Err(Error::new(
                "explore.stuck",
                format_args!(
                    "{} stays {} since step {}",
                    watched.path, watched.value, watched.since
                ),
            ));
        }
    }
    Ok(())
}

fn value_at(scene: &Scene<'_>, path: &str) -> Result<Value> {
    let steps: Vec<_> = path.split('.').collect();
    scene.value(steps[0], &steps[1..])
}

impl<P: Project> Scenario<P> {
    pub fn explore(
        &mut self,
        search: &Search<'_>,
        mut choose: impl FnMut(&mut Random, &World) -> P::Input,
    ) -> Result<u64> {
        let over = Condition::parse_all(search.over)?;
        let mut random = Random::new(search.seed);
        let mut input = P::Input::default();
        let (mut held, every) = (0, search.every.max(1));
        let begun = self.session.step;
        let scene = self.session.scene(&mut self.project);
        let mut watched = Vec::new();
        for path in search.moves {
            watched.push(Watched {
                path,
                value: value_at(&scene, path)?,
                since: begun,
            });
        }
        for ran in 0..=search.steps {
            if !over.is_empty() && self.missing(&over)?.is_empty() {
                return Ok(ran);
            }
            if ran > 0 && (ran.is_multiple_of(every) || ran == search.steps) {
                let step = self.session.step;
                let scene = self.session.scene(&mut self.project);
                check_numbers(&scene)?;
                search.area.map_or(Ok(()), |area| check_area(&scene, area))?;
                check_moves(&scene, &mut watched, step, search.patience)?;
            }
            if ran == search.steps {
                break;
            }
            if held == 0 {
                input = choose(&mut random, self.project.world());
                held = 1 + random.next_u64() % search.hold.max(1);
            }
            held -= 1;
            self.session.advance(&mut self.project, &input)?;
        }
        Ok(search.steps)
    }
}
