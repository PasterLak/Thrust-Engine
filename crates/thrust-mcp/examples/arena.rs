use std::process::ExitCode;
use thrust_agent::{Agent, Bounds, Camera, Picture, Project, Setup};
use thrust_core::math::Vec3;
use thrust_core::{EventLog, Result};
use thrust_ecs::{
    Commands, Component, Entity, Query, RandomStream, Res, ResMut, Resource, Schedule, ScheduleBuilder, With,
    Without, World, WorldLimits,
};
use thrust_jobs::{Jobs, JobsConfig};
use thrust_reflect::reflect;

const STEP: f32 = 1.0 / 60.0;
const HALF_SIZE: f32 = 20.0;
const REACH: f32 = 1.2;
const PICTURE: u32 = 160;

struct Position(Vec3);
reflect!(struct Position(value));
impl Component for Position {}

struct Enemy {
    speed: f32,
}
reflect!(struct Enemy { speed });
impl Component for Enemy {}

struct Health {
    points: i32,
}
reflect!(struct Health { points });
impl Component for Health {}

struct Player;
reflect!(struct Player);
impl Component for Player {}

struct Door {
    open: bool,
}
reflect!(struct Door { open });
impl Component for Door {}

#[derive(Default)]
struct Move {
    x: f32,
    z: f32,
    strike: bool,
}
reflect!(struct Move { x, z, strike });
impl Resource for Move {}

#[derive(Default)]
struct Score {
    kills: u32,
}
reflect!(struct Score { kills });
impl Resource for Score {}

type OnlyPlayer = With<Player>;
type OnlyEnemies = (With<Enemy>, Without<Player>);

fn walk(input: Res<Move>, mut player: Query<&mut Position, OnlyPlayer>) {
    let way = Vec3::new(input.x, 0.0, input.z).clamp_length_max(1.0);
    player.each(|position| {
        let edge = Vec3::splat(HALF_SIZE);
        position.0 = (position.0 + way * 6.0 * STEP).clamp(-edge, edge);
    });
}

fn chase(
    mut random: RandomStream,
    player: Query<&Position, OnlyPlayer>,
    mut enemies: Query<(&mut Position, &Enemy), Without<Player>>,
) {
    let Some(target) = player.iter().next().map(|position| position.0) else {
        return;
    };
    enemies.each(|(position, enemy)| {
        let drift = Vec3::new(random.range(-1.0, 1.0), 0.0, random.range(-1.0, 1.0));
        let way = (target - position.0).normalize_or_zero() + drift;
        position.0 += way * enemy.speed * STEP;
    });
}

fn strike(
    input: Res<Move>,
    mut score: ResMut<Score>,
    mut log: ResMut<EventLog>,
    mut commands: Commands,
    player: Query<&Position, OnlyPlayer>,
    mut enemies: Query<(Entity, &Position, &mut Health), OnlyEnemies>,
) {
    let Some(from) = player.iter().next().map(|position| position.0) else {
        return;
    };
    enemies.each(|(entity, position, health)| {
        if input.strike && position.0.distance(from) < REACH {
            health.points -= 1;
        }
        if health.points <= 0 {
            commands.despawn(entity);
            score.kills += 1;
            log.push("arena.kill", format!("enemy {entity:?}"));
        }
    });
}

fn open_door(enemies: Query<Entity, OnlyEnemies>, mut log: ResMut<EventLog>, mut doors: Query<&mut Door>) {
    let clear = enemies.iter().next().is_none();
    doors.each(|door| {
        if clear && !door.open {
            door.open = true;
            log.push("arena.door", "the door opened");
        }
    });
}

struct Arena {
    world: World,
    schedule: Schedule,
    jobs: Jobs,
}

impl Arena {
    fn new() -> Result<Self> {
        let jobs = Jobs::new(JobsConfig {
            workers: 2,
            guests: 1,
        })
        .map_err(|error| thrust_core::Error::new(error.code(), error))?;
        let mut world = World::new(WorldLimits {
            seed: 7,
            ..WorldLimits::default()
        });
        world.insert_resource(Move::default());
        world.insert_resource(Score::default());
        world.insert_resource(EventLog::new(128));
        world.spawn((Player, Position(Vec3::ZERO), Health { points: 10 }))?;
        world.spawn((Door { open: false }, Position(Vec3::new(8.0, 0.0, 0.0))))?;
        for index in 0..5u8 {
            let angle = f32::from(index) * 1.256;
            let place = Vec3::new(angle.cos(), 0.0, angle.sin()) * 9.0;
            world.spawn((Enemy { speed: 2.0 }, Position(place), Health { points: 3 }))?;
        }
        let mut builder = ScheduleBuilder::new();
        let systems = [
            builder.add(walk),
            builder.add(chase),
            builder.add(strike),
            builder.add(open_door),
        ];
        builder.chain(&systems);
        let schedule = builder.build(&mut world)?;
        Ok(Self {
            world,
            schedule,
            jobs,
        })
    }
}

impl Project for Arena {
    type Input = Move;

    fn world(&mut self) -> &mut World {
        &mut self.world
    }

    fn step(&mut self, input: &Move) -> Result<()> {
        if let Some(mut held) = self.world.resource_mut::<Move>() {
            *held = Move { ..*input };
        }
        self.schedule.run(&mut self.world, &self.jobs)
    }

    fn camera(&mut self) -> Option<Camera> {
        Some(Camera {
            eye: Vec3::new(-14.0, 9.0, 0.0),
            forward: Vec3::new(0.85, -0.5, 0.0),
            vertical_fov: 60f32.to_radians(),
            aspect: 16.0 / 9.0,
        })
    }

    fn picture(&mut self) -> Result<Picture> {
        let mut rgba = [30, 34, 40, 255].repeat((PICTURE * PICTURE) as usize);
        for entity in self.world.entities() {
            let Some(position) = self.world.get::<Position>(entity) else {
                continue;
            };
            let color = if self.world.get::<Player>(entity).is_some() {
                [90, 200, 120, 255]
            } else if self.world.get::<Enemy>(entity).is_some() {
                [220, 80, 70, 255]
            } else {
                [230, 200, 90, 255]
            };
            let place = |value: f32| ((value / HALF_SIZE * 0.5 + 0.5) * PICTURE as f32) as i32;
            for y in place(position.0.z) - 3..place(position.0.z) + 3 {
                for x in place(position.0.x) - 3..place(position.0.x) + 3 {
                    let inside = 0..PICTURE as i32;
                    if inside.contains(&x) && inside.contains(&y) {
                        let start = (y * PICTURE as i32 + x) as usize * 4;
                        rgba[start..start + 4].copy_from_slice(&color);
                    }
                }
            }
        }
        Ok(Picture {
            size: [PICTURE; 2],
            rgba,
        })
    }

    fn systems(&mut self) -> Vec<&'static str> {
        self.schedule.system_names().collect()
    }
}

fn start() -> Result<()> {
    let mut arena = Arena::new()?;
    let setup = Setup::new("arena")
        .component::<Position>()
        .component::<Enemy>()
        .component::<Health>()
        .component::<Player>()
        .component::<Door>()
        .resource::<Move>()
        .resource::<Score>()
        .bounds::<Position>(|position| Bounds {
            center: position.0,
            radius: 0.5,
        });
    let mut agent = Agent::start(setup)?;
    println!("arena waits at {}", agent.endpoint().display());
    agent.serve(&mut arena);
    Ok(())
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
