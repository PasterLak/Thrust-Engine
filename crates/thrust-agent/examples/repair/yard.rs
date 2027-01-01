use thrust_agent::{Bounds, Project, Setup};
use thrust_core::math::Vec3;
use thrust_core::{Error, EventLog, Result};
use thrust_ecs::{
    Component, Entity, Query, Res, ResMut, Resource, Schedule, ScheduleBuilder, Without, World,
};
use thrust_jobs::{Jobs, JobsConfig};
use thrust_reflect::reflect;

const STEP: f32 = 1.0 / 60.0;
const ROWS: [f32; 3] = [-8.0, 0.0, 8.0];
pub const CARRIERS: usize = 12;

pub struct Position(pub Vec3);
reflect!(struct Position(value));
impl Component for Position {}

pub struct Carrier {
    pub pace: f32,
    pub battery: f32,
    pub charging: bool,
    pub loaded: bool,
    pub trips: u32,
}
reflect!(struct Carrier { pace, battery, charging, loaded, trips });
impl Component for Carrier {}

pub struct Route {
    pub from: Entity,
    pub to: Entity,
    pub charger: Entity,
}
reflect!(struct Route { from, to, charger });
impl Component for Route {}

pub struct Pile;
reflect!(struct Pile);
impl Component for Pile {}

pub struct Depot {
    pub stock: u32,
    pub room: u32,
}
reflect!(struct Depot { stock, room });
impl Component for Depot {}

pub struct Charger {
    pub power: f32,
    pub plugs: f32,
}
reflect!(struct Charger { power, plugs });
impl Component for Charger {}

pub struct Rules {
    pub walk: f32,
    pub reach: f32,
    pub drain: f32,
    pub low_battery: f32,
    pub spread: f32,
}
reflect!(struct Rules { walk, reach, drain, low_battery, spread });
impl Resource for Rules {}

pub struct Truck {
    pub every: u32,
    pub takes: u32,
    pub waited: u32,
}
reflect!(struct Truck { every, takes, waited });
impl Resource for Truck {}

#[derive(Default)]
pub struct Score {
    pub delivered: u32,
}
reflect!(struct Score { delivered });
impl Resource for Score {}

#[derive(Default)]
pub struct Nothing;
reflect!(struct Nothing);

fn goal(carrier: &Carrier, route: &Route) -> Entity {
    match (carrier.charging, carrier.loaded) {
        (true, _) => route.charger,
        (false, true) => route.to,
        (false, false) => route.from,
    }
}

type Places<'w> = Query<'w, &'static Position, Without<Carrier>>;

fn walk(rules: Res<Rules>, places: Places<'_>, mut carriers: Query<(&mut Position, &mut Carrier, &Route)>) {
    let mut middle = Vec3::ZERO;
    carriers.each(|(position, _, _)| middle += position.0 / CARRIERS as f32);
    carriers.each(|(position, carrier, route)| {
        carrier.charging |= carrier.battery < rules.low_battery;
        let Some(place) = places.get(goal(carrier, route)) else {
            return;
        };
        let way = place.0 - position.0;
        if way.length() < rules.reach || carrier.battery <= 0.0 {
            return;
        }
        let speed = rules.walk * carrier.pace * carrier.battery.clamp(0.5, 1.0);
        let apart = (position.0 - middle).normalize_or_zero() * rules.spread;
        position.0 += (way.normalize() * speed + apart) * STEP;
        carrier.battery = (carrier.battery - rules.drain * STEP).max(0.0);
    });
}

fn work(
    rules: Res<Rules>,
    mut score: ResMut<Score>,
    places: Places<'_>,
    piles: Query<&Pile>,
    chargers: Query<&Charger>,
    mut depots: Query<&mut Depot>,
    mut carriers: Query<(&Position, &mut Carrier, &Route)>,
) {
    carriers.each(|(position, carrier, route)| {
        let goal = goal(carrier, route);
        let near = |place: &Position| place.0.distance(position.0) < rules.reach;
        if !places.get(goal).is_some_and(near) {
            return;
        }
        if carrier.charging {
            if let Some(charger) = chargers.get(goal) {
                carrier.battery += charger.power / charger.plugs * STEP;
                carrier.charging = carrier.battery < 1.0;
            }
        } else if carrier.loaded {
            if let Some(depot) = depots.get_mut(goal).filter(|depot| depot.stock < depot.room) {
                depot.stock += 1;
                carrier.loaded = false;
                carrier.trips += 1;
                score.delivered += 1;
            }
        } else if piles.get(goal).is_some() {
            carrier.loaded = true;
        }
    });
}

fn collect(mut truck: ResMut<Truck>, mut log: ResMut<EventLog>, mut depots: Query<&mut Depot>) {
    truck.waited += 1;
    if truck.waited < truck.every {
        return;
    }
    truck.waited = 0;
    depots.each(|depot| depot.stock = depot.stock.saturating_sub(truck.takes));
    log.push("yard.truck", "the truck emptied the depots");
}

pub struct Yard {
    pub world: World,
    schedule: Schedule,
    jobs: Jobs,
    step: u64,
}

fn start(index: usize, shift: f32) -> Vec3 {
    Vec3::new(index as f32 * 1.3 - 7.0 + shift, 0.0, ROWS[index % 3] * 0.6)
}

impl Yard {
    pub fn new() -> Result<Self> {
        let jobs = Jobs::new(JobsConfig {
            workers: 1,
            guests: 1,
        })
        .map_err(|error| Error::new(error.code(), error))?;
        let mut world = World::default();
        world.insert_resource(Rules {
            walk: 3.0,
            reach: 0.3,
            drain: 0.015,
            low_battery: 0.2,
            spread: 0.05,
        });
        world.insert_resource(Truck {
            every: 1200,
            takes: 10,
            waited: 0,
        });
        world.insert_resource(Score::default());
        world.insert_resource(EventLog::new(64));
        let mut routes = Vec::with_capacity(ROWS.len());
        for z in ROWS {
            let from = world.spawn((Pile, Position(Vec3::new(-10.0, 0.0, z))))?;
            let depot = Depot { stock: 0, room: 10 };
            let to = world.spawn((depot, Position(Vec3::new(10.0, 0.0, z))))?;
            let charger = Charger {
                power: 0.25,
                plugs: 1.0,
            };
            let charger = world.spawn((charger, Position(Vec3::new(0.0, 0.0, z + 3.0))))?;
            routes.push([from, to, charger]);
        }
        for index in 0..CARRIERS {
            let [from, to, charger] = routes[index % 3];
            let carrier = Carrier {
                pace: 0.9 + (index * 5 % CARRIERS) as f32 * 0.02,
                battery: 1.0,
                charging: false,
                loaded: false,
                trips: 0,
            };
            world.spawn((carrier, Route { from, to, charger }, Position(start(index, 0.0))))?;
        }
        let mut builder = ScheduleBuilder::new();
        let systems = [builder.add(walk), builder.add(work), builder.add(collect)];
        builder.chain(&systems);
        let schedule = builder.build(&mut world)?;
        Ok(Self {
            world,
            schedule,
            jobs,
            step: 0,
        })
    }

    pub fn restart(&mut self, shift: f32) -> Result<()> {
        let mut index = 0;
        let mut carriers = self.world.query::<(&mut Position, &mut Carrier), ()>()?;
        carriers.on(&mut self.world)?.each(|(position, carrier)| {
            position.0 = start(index, shift);
            index += 1;
            *carrier = Carrier {
                battery: 1.0,
                charging: false,
                loaded: false,
                trips: 0,
                ..*carrier
            };
        });
        let mut depots = self.world.query::<&mut Depot, ()>()?;
        depots.on(&mut self.world)?.each(|depot| depot.stock = 0);
        if let Some(mut truck) = self.world.resource_mut::<Truck>() {
            truck.waited = 0;
        }
        self.world.insert_resource(Score::default());
        Ok(())
    }

    pub fn trips(&mut self) -> Result<Vec<u32>> {
        let mut carriers = self.world.query::<&Carrier, ()>()?;
        let carriers = carriers.on(&mut self.world)?;
        Ok(carriers.iter().map(|carrier| carrier.trips).collect())
    }
}

impl Project for Yard {
    type Input = Nothing;

    fn world(&mut self) -> &mut World {
        &mut self.world
    }

    fn step(&mut self, _: &Nothing) -> Result<()> {
        self.step += 1;
        if let Some(mut log) = self.world.resource_mut::<EventLog>() {
            log.set_step(self.step);
        }
        self.schedule.run(&mut self.world, &self.jobs)
    }

    fn systems(&mut self) -> Vec<&'static str> {
        self.schedule.system_names().collect()
    }

    fn measures(&mut self) -> Vec<(&'static str, f64)> {
        let carriers = self
            .world
            .entities()
            .filter_map(|entity| self.world.get::<Carrier>(entity));
        let (mut trips, mut least, mut flat) = (0, u32::MAX, 0);
        for carrier in carriers {
            trips += carrier.trips;
            least = least.min(carrier.trips);
            flat += u32::from(carrier.battery <= 0.0);
        }
        vec![
            ("delivered", trips.into()),
            ("least_trips", least.into()),
            ("flat_batteries", flat.into()),
        ]
    }
}

pub fn setup(name: &str) -> Setup {
    Setup::new(name)
        .component::<Position>()
        .component::<Carrier>()
        .component::<Route>()
        .component::<Pile>()
        .component::<Depot>()
        .component::<Charger>()
        .resource::<Rules>()
        .resource::<Truck>()
        .resource::<Score>()
        .notes(&[
            ("Position", "metres"),
            ("Carrier.pace", "share of Rules.walk"),
            ("Carrier.battery", "0 flat, 1 full, slower below"),
            ("Route", "from a pile, to a depot"),
            ("Depot", "crates in it and the most it takes"),
            ("Charger.power", "batteries a second, shared by its plugs"),
            ("Rules.walk", "metres a second"),
            ("Rules.reach", "metres at which a carrier has arrived"),
            ("Rules.drain", "battery a second while walking"),
            ("Rules.low_battery", "below it a carrier goes to charge"),
            ("Rules.spread", "metres a second away from the crowd"),
            ("Truck.every", "steps between two visits"),
            ("Truck.takes", "most crates from each depot"),
            ("Truck.waited", "steps since the last visit"),
        ])
        .bounds::<Position>(|position| Bounds {
            center: position.0,
            radius: 0.5,
        })
}
