#![allow(clippy::unwrap_used, dead_code)]

use serde_json::Value;
use thrust_agent::{Bounds, Camera, Picture, Project, Session, Setup};
use thrust_core::math::Vec3;
use thrust_core::{Error, EventLog, MemoryKind, MemoryReport, Result};
use thrust_ecs::{
    Commands, Component, Entity, Query, RandomStream, Res, ResMut, Resource, Schedule, ScheduleBuilder, With,
    World,
};
use thrust_jobs::{Jobs, JobsConfig};
use thrust_reflect::reflect;

pub struct Position(pub Vec3);
reflect!(struct Position(value));
impl Component for Position {}

pub struct Health {
    pub points: i32,
    pub armor: f32,
}
reflect!(struct Health { points, armor });
impl Component for Health {}

pub struct Player;
reflect!(struct Player);
impl Component for Player {}

pub struct Door;
reflect!(struct Door);
impl Component for Door {}

#[derive(Default, Clone, Copy)]
pub struct Steer {
    pub x: f32,
    pub fail: bool,
}
reflect!(struct Steer { x, fail });
impl Resource for Steer {}

pub struct Score {
    pub points: u32,
}
reflect!(struct Score { points });
impl Resource for Score {}

pub struct Device;
impl Resource for Device {}

fn drive(steer: Res<Steer>, mut players: Query<&mut Position, With<Player>>) {
    players.each(|position| position.0.x += steer.x);
}

fn shake(mut random: RandomStream, mut positions: Query<&mut Position>) {
    positions.each(|position| position.0.y = random.unit());
}

fn decay(
    mut commands: Commands,
    mut score: ResMut<Score>,
    mut log: ResMut<EventLog>,
    mut lives: Query<(Entity, &mut Health)>,
) {
    lives.each(|(entity, health)| {
        health.points -= 1;
        if health.points == 0 {
            commands.despawn(entity);
            score.points += 1;
            log.push("game.death", format!("{entity:?}"));
        }
    });
}

pub struct Game {
    pub world: World,
    schedule: Schedule,
    jobs: Jobs,
    pub hidden: f32,
    pub leak: Vec<u8>,
    pub fuse: Option<u32>,
    pub plant: Option<fn(&mut World)>,
}

impl Game {
    pub fn new() -> Self {
        let jobs = Jobs::new(JobsConfig {
            workers: 1,
            guests: 1,
        })
        .unwrap();
        let mut world = World::default();
        world.insert_resource(Steer::default());
        world.insert_resource(Score { points: 0 });
        world.insert_resource(EventLog::new(16));
        world.insert_resource(Device);
        world.spawn((Player, Position(Vec3::ZERO))).unwrap();
        world.spawn((Door, Position(Vec3::X * 10.0))).unwrap();
        for index in 1..=6 {
            let place = Vec3::new(3.0, 0.0, index as f32);
            let health = Health {
                points: index * 50,
                armor: 0.1,
            };
            world.spawn((Position(place), health)).unwrap();
        }
        let mut builder = ScheduleBuilder::new();
        let systems = [builder.add(drive), builder.add(shake), builder.add(decay)];
        builder.chain(&systems);
        let schedule = builder.build(&mut world).unwrap();
        Self {
            world,
            schedule,
            jobs,
            hidden: 0.0,
            leak: Vec::new(),
            fuse: None,
            plant: None,
        }
    }

    pub fn player_x(&mut self) -> f32 {
        let mut query = self.world.query::<&Position, With<Player>>().unwrap();
        query
            .on(&mut self.world)
            .unwrap()
            .iter()
            .map(|position| position.0.x)
            .sum()
    }
}

impl Project for Game {
    type Input = Steer;

    fn world(&mut self) -> &mut World {
        &mut self.world
    }

    fn step(&mut self, input: &Steer) -> Result<()> {
        if input.fail {
            return Err(Error::new("game.failed", "the input asked for it"));
        }
        if let Some(fuse) = &mut self.fuse {
            *fuse -= 1;
            assert!(*fuse > 0, "the fuse burnt down");
        }
        let steer = Steer {
            x: input.x + self.hidden,
            ..*input
        };
        *self.world.resource_mut::<Steer>().unwrap() = steer;
        self.schedule.run(&mut self.world, &self.jobs)?;
        if let Some(plant) = self.plant {
            plant(&mut self.world);
        }
        Ok(())
    }

    fn camera(&mut self) -> Option<Camera> {
        Some(Camera {
            eye: Vec3::new(-5.0, 0.0, 0.0),
            forward: Vec3::X,
            vertical_fov: 1.0,
            aspect: 1.5,
        })
    }

    fn picture(&mut self) -> Result<Picture> {
        let shade = self.player_x() as u8;
        Ok(Picture {
            size: [8, 4],
            rgba: [shade, 0, 0, 255].repeat(32),
        })
    }

    fn systems(&mut self) -> Vec<&'static str> {
        self.schedule.system_names().collect()
    }

    fn measures(&mut self) -> Vec<(&'static str, f64)> {
        vec![("answer", 42.0)]
    }

    fn memory(&mut self, report: &mut MemoryReport) {
        report.add("leak", MemoryKind::Ram, self.leak.len());
        report.limit("leak", MemoryKind::Ram, 1000);
    }
}

pub fn setup(name: &str) -> Setup {
    let mut setup = Setup::new(name)
        .component::<Position>()
        .component::<Health>()
        .component::<Player>()
        .component::<Door>()
        .resource::<Steer>()
        .resource::<Score>()
        .notes(&[("Health.armor", "0 to 1"), ("Health.armour", "misspelt")])
        .bounds::<Position>(|position| Bounds {
            center: position.0,
            radius: 0.5,
        });
    setup.folder = std::env::temp_dir().join(format!("thrust-agent-test-{name}-{}", std::process::id()));
    setup
}

pub struct Bench {
    pub game: Game,
    pub session: Session<Game>,
    folder: std::path::PathBuf,
}

impl Bench {
    pub fn new(name: &str) -> Self {
        let setup = setup(name);
        Self {
            folder: setup.folder.clone(),
            game: Game::new(),
            session: Session::new(setup),
        }
    }

    pub fn ok(&mut self, request: Value) -> Value {
        let mut answer = self.session.answer(&mut self.game, &request);
        assert!(answer.get("ok").is_some(), "{request} gave {answer}");
        answer["ok"].take()
    }

    pub fn code(&mut self, request: Value) -> String {
        let answer = self.session.answer(&mut self.game, &request);
        assert!(answer.get("error").is_some(), "{request} gave {answer}");
        answer["error"]["code"].as_str().unwrap().into()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
