use thrust_app::{Command, Game, Next, Step};
use thrust_core::math::{Quat, Vec2, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_ecs::{Component, QueryState, Resource, World};
use thrust_physics::{BodyDesc, RigidBodies, Shape, Terrain};
use thrust_reflect::{Registry, reflect};

pub const FIELD: Vec2 = vec2(10.0, 5.5);
pub const GOAL: f32 = 1.6;
pub const BALL: f32 = 0.22;
pub const PLAYER: f32 = 0.35;
const SPEED: f32 = 5.0;
const PLACES: [Vec2; 5] = [
    vec2(3.0, 0.0),
    vec2(0.0, 2.5),
    vec2(0.0, -2.5),
    vec2(5.0, 2.0),
    vec2(5.0, -2.0),
];

#[derive(Default)]
pub struct Orders {
    pub walk: Vec2,
    pub restart: bool,
    pub leave: bool,
}

impl Command for Orders {
    fn settle(&mut self) {
        self.restart = false;
    }
}

#[derive(Clone, Copy)]
pub struct Spot {
    pub before: Vec2,
    pub now: Vec2,
}
reflect!(struct Spot { before, now });
impl Component for Spot {}

impl Spot {
    fn at(place: Vec2) -> Self {
        Self {
            before: place,
            now: place,
        }
    }

    fn go(&mut self, now: Vec2) {
        (self.before, self.now) = (self.now, now);
    }

    pub fn between(&self, part: f32) -> Vec2 {
        self.before.lerp(self.now, part)
    }
}

pub struct Ball {
    pub body: u32,
    pub scored: bool,
}
reflect!(struct Ball { body, scored });
impl Component for Ball {}

pub struct Score {
    pub player: Spot,
    pub goals: u32,
    pub seconds: f32,
}
reflect!(struct Score { player, goals, seconds });
impl Resource for Score {}

type Balls = QueryState<(&'static mut Ball, &'static mut Spot), ()>;

pub struct Match {
    world: World,
    balls: Balls,
    bodies: RigidBodies,
    registry: Registry,
}

fn stadium() -> RigidBodies {
    let mut bodies = RigidBodies::new(PLAYER, 1.7);
    bodies.add_terrain(&Terrain {
        heights: &[0.0; 41 * 41],
        columns: 41,
        origin: vec3(-20.0, 0.0, -20.0),
        spacing: 1.0,
    });
    let side = (FIELD.y - GOAL) * 0.5;
    for sign in [-1.0, 1.0] {
        let long = vec3(FIELD.x + 1.0, 1.0, 0.25);
        bodies.add_wall(vec3(0.0, 1.0, sign * (FIELD.y + 0.25)), long, 0.0);
        let post = vec3(FIELD.x + 0.25, 1.0, sign * (GOAL + side));
        bodies.add_wall(post, vec3(0.25, 1.0, side), 0.0);
    }
    bodies.add_wall(vec3(-FIELD.x - 0.25, 1.0, 0.0), vec3(0.25, 1.0, FIELD.y), 0.0);
    bodies
}

impl Match {
    pub fn new() -> Result<Self> {
        let mut registry = Registry::default();
        registry
            .component::<Ball>()
            .component::<Spot>()
            .resource::<Score>();
        let (mut world, mut bodies) = (World::default(), stadium());
        let shape = Shape::ball(Vec3::ZERO, BALL);
        for place in PLACES {
            let desc = BodyDesc {
                rotation: Quat::IDENTITY,
                position: vec3(place.x, BALL, place.y),
                mass: 0.43,
                friction: 0.7,
                bounce: 0.5,
                drag: 0.8,
                buoyancy: 0.0,
            };
            let body = bodies.add(&shape, desc) as u32;
            world.spawn((Ball { body, scored: false }, Spot::at(place)))?;
        }
        world.insert_resource(Score {
            player: Spot::at(vec2(-4.0, 0.0)),
            goals: 0,
            seconds: 0.0,
        });
        let balls = world.query()?;
        Ok(Self {
            world,
            balls,
            bodies,
            registry,
        })
    }

    pub fn score(&self) -> Result<&Score> {
        self.world
            .resource()
            .ok_or_else(|| Error::new("kickabout.score", "missing"))
    }

    pub fn balls(&self) -> impl Iterator<Item = (&Ball, &Spot)> {
        self.world
            .entities()
            .filter_map(|entity| Some((self.world.get(entity)?, self.world.get(entity)?)))
    }

    pub fn is_won(&self) -> bool {
        self.balls().all(|(ball, _)| ball.scored)
    }

    pub fn hash(&self) -> Result<u64> {
        self.world.state_hash(self.registry.codecs())
    }

    fn walk(&mut self, orders: &Orders, step: Step, won: bool) -> Result<Vec2> {
        let score = self.world.resource_mut::<Score>();
        let mut score = score.ok_or_else(|| Error::new("kickabout.score", "missing"))?;
        let way = orders.walk.clamp_length_max(1.0) * SPEED * step.seconds;
        let edge = FIELD - PLAYER;
        let place = (score.player.now + way).clamp(-edge, edge);
        score.player.go(place);
        if !won {
            score.seconds += step.seconds;
        }
        Ok(place)
    }
}

impl Game for Match {
    type Command = Orders;

    fn step(&mut self, step: Step, orders: &Orders) -> Result<Next> {
        if orders.leave {
            return Ok(Next::End);
        }
        if orders.restart {
            *self = Self::new()?;
        }
        let won = self.is_won();
        let feet = self.walk(orders, step, won)?;
        self.bodies
            .advance(step.seconds, Some(vec3(feet.x, 0.0, feet.y)), |_, _| {});
        let mut goals = 0;
        for (ball, spot) in self.balls.on(&mut self.world)?.iter_mut() {
            let place = self.bodies.place(ball.body as usize).translation;
            spot.go(vec2(place.x, place.z));
            if !ball.scored && place.x > FIELD.x + BALL {
                ball.scored = true;
                goals += 1;
            }
        }
        if let Some(mut score) = self.world.resource_mut::<Score>() {
            score.goals += goals;
        }
        Ok(Next::Go)
    }
}
