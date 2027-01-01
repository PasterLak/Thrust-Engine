use crate::yard::{CARRIERS, Carrier, Charger, Nothing, Route, Rules, Truck, Yard, setup};
use serde_json::json;
use std::path::Path;
use thrust_agent::{Project, Session};
use thrust_core::{Error, EventLog, Result};
use thrust_ecs::{Entity, World};

pub const LEVELS: usize = 6;
pub const STEPS: u32 = 7200;
pub const LEAST_DELIVERED: u32 = 60;
pub const MOST_DELIVERED: u32 = 75;
pub const LEAST_TRIPS: u32 = 4;
const SHIFTS: [f32; 3] = [0.0, 0.7, -1.1];

fn rules(world: &mut World, change: impl Fn(&mut Rules)) {
    if let Some(mut rules) = world.resource_mut::<Rules>() {
        change(&mut rules);
    }
}

fn of<T: thrust_ecs::Component>(world: &World, index: usize) -> Option<Entity> {
    let mut found = world
        .entities()
        .filter(|entity| world.get::<T>(*entity).is_some());
    found.nth(index)
}

fn plant(world: &mut World, level: usize) {
    match level {
        1 => rules(world, |rules| rules.walk = 0.0),
        2 => {
            let route = of::<Carrier>(world, 7).and_then(|entity| world.get_mut::<Route>(entity));
            if let Some(mut route) = route {
                route.to = route.from;
            }
        }
        3 => rules(world, |rules| rules.reach = 0.002),
        4 => {
            if let Some(mut truck) = world.resource_mut::<Truck>() {
                truck.every = 12_000;
            }
        }
        5 => rules(world, |rules| rules.low_battery = 0.03),
        6 => {
            let charger = of::<Charger>(world, 1).and_then(|entity| world.get_mut::<Charger>(entity));
            if let Some(mut charger) = charger {
                *charger = Charger {
                    power: 0.0,
                    plugs: 0.0,
                };
            }
        }
        _ => {}
    }
}

pub fn brief() -> String {
    format!(
        "{CARRIERS} carriers bring crates from piles to depots, charge on the way, and a truck empties the \
         depots. In {STEPS} steps from the start a sound yard delivers {LEAST_DELIVERED} to {MOST_DELIVERED} \
         crates and each carrier makes at least {LEAST_TRIPS} trips. This yard does not. Find the one wrong \
         value or group of values, repair it, and save the state with a file"
    )
}

pub fn broken(level: usize) -> Result<Yard> {
    if level > LEVELS {
        return Err(Error::new(
            "repair.level",
            format_args!("levels are 1 to {LEVELS}"),
        ));
    }
    let mut yard = Yard::new()?;
    plant(&mut yard.world, level);
    if let Some(mut log) = yard.world.resource_mut::<EventLog>() {
        log.push("yard.brief", brief());
    }
    Ok(yard)
}

fn play(yard: &mut Yard, shift: f32) -> Result<u32> {
    yard.restart(shift)?;
    for _ in 0..STEPS {
        yard.step(&Nothing)?;
    }
    let trips = yard.trips()?;
    let delivered = trips.iter().sum();
    let wrong = |what: String| Err(Error::new("repair.still_broken", what));
    if trips.len() != CARRIERS {
        return wrong(format!("the yard has {} carriers", trips.len()));
    }
    if !(LEAST_DELIVERED..=MOST_DELIVERED).contains(&delivered) {
        return wrong(format!("{delivered} crates were delivered"));
    }
    let least = trips.iter().min().copied().unwrap_or(0);
    if least < LEAST_TRIPS {
        return wrong(format!("a carrier made only {least} trips"));
    }
    Ok(delivered)
}

pub fn judge(yard: &mut Yard) -> Result<[u32; 3]> {
    let mut delivered = [0; 3];
    for (count, shift) in delivered.iter_mut().zip(SHIFTS) {
        *count = play(yard, shift)?;
    }
    Ok(delivered)
}

pub fn judge_file(file: &Path) -> Result<[u32; 3]> {
    let mut setup = setup("repair");
    if let Some(folder) = file.parent() {
        setup.folder = folder.into();
    }
    let mut yard = Yard::new()?;
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let request = json!({ "do": "state", "action": "load", "name": name });
    let answer = Session::new(setup).answer(&mut yard, &request);
    if let Some(error) = answer.get("error") {
        return Err(Error::new("repair.state", error));
    }
    judge(&mut yard)
}
