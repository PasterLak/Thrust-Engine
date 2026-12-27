mod drops;
mod skin;

use super::soft::touch::{Partner, nearest, plain};
use super::{RigidBodies, STEP, vector};
use drops::Drops;
use rapier3d::prelude::{Aabb, QueryFilter};
use thrust_core::math::Vec3;

pub use skin::{Skin, SkinDesc};

const SWEEPS: usize = 3;
const FASTEST: f32 = 12.0;
const TOUCHES: usize = 3;
const CALM: f32 = 0.08;
const FLICKER: f32 = 0.3;
const PATIENCE: f32 = 1.0;
const STIRS: f32 = 0.1;
const LEAPS: f32 = 0.4;
const GOLDEN: f32 = 2.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterDesc {
    pub spacing: f32,
    pub most: usize,
    pub density: f32,
    pub thickness: f32,
    pub friction: f32,
}

#[derive(Clone, Copy)]
struct Shore {
    drop: u32,
    partner: u32,
    place: Vec3,
    normal: Vec3,
}

#[derive(Clone)]
pub(super) struct Water {
    desc: WaterDesc,
    drops: Drops,
    shores: Vec<Shore>,
    first: Vec<u32>,
    partners: Vec<Partner>,
    free: Vec<f32>,
    leans: Vec<Vec3>,
    owed: f32,
    layer: u32,
    still: f32,
}

impl Default for WaterDesc {
    fn default() -> Self {
        Self {
            spacing: 0.05,
            most: 4096,
            density: 1000.0,
            thickness: 0.05,
            friction: 0.02,
        }
    }
}

impl Water {
    fn asleep(&self) -> bool {
        self.still >= PATIENCE
    }

    fn bounds(&self, around: f32) -> Option<[Vec3; 2]> {
        let places = || self.drops.places.iter().copied();
        let (low, high) = (places().reduce(Vec3::min)?, places().reduce(Vec3::max)?);
        Some([low - around, high + around])
    }

    fn touch(&mut self) {
        self.free.clear();
        self.free.resize(self.drops.count(), 1.0);
        self.leans.clear();
        self.leans.resize(self.drops.count(), Vec3::ZERO);
        for shore in &self.shores {
            let index = shore.drop as usize;
            let place = self.drops.places[index];
            let gone = self.partners[shore.partner as usize].gone(place);
            let gap = (place - shore.place - gone).dot(shore.normal);
            if gap < self.drops.reach() {
                let [taken, steep] = self.drops.wall(gap.max(0.0));
                self.free[index] *= 1.0 - taken;
                self.leans[index] += shore.normal * steep;
            }
        }
    }

    fn push_back(&mut self, mass: f32) {
        let much = self.drops.spacing * mass / STEP;
        for shore in &self.shores {
            let index = shore.drop as usize;
            let partner = &mut self.partners[shore.partner as usize];
            if !partner.moves() || self.drops.press[index] == 0.0 {
                continue;
            }
            let place = self.drops.places[index];
            let gap = (place - shore.place - partner.gone(place)).dot(shore.normal);
            let [_, steep] = self.drops.wall(gap.max(0.0));
            let impulse = shore.normal * (-steep * self.drops.press[index] * much);
            partner.shove(place, impulse, STEP);
        }
    }

    fn keep_out(&mut self, mass: f32) {
        let skin = self.drops.spacing * 0.5;
        for shore in &self.shores {
            let partner = &mut self.partners[shore.partner as usize];
            let index = shore.drop as usize;
            let place = &mut self.drops.places[index];
            let goal = shore.place + partner.gone(*place) + shore.normal * skin;
            let deep = (goal - *place).dot(shore.normal);
            if deep <= 0.0 {
                continue;
            }
            let slid = *place - self.drops.before[index] - partner.speed(*place) * STEP;
            let slid = slid - shore.normal * slid.dot(shore.normal);
            let light = 1.0 / mass;
            let share = light / (light + partner.give(*place, shore.normal));
            let push = shore.normal * (deep * share) - slid * self.desc.friction;
            *place += push;
            partner.shove(*place, push * (-mass / STEP), STEP);
        }
    }

    fn step(&mut self, pull: Vec3) {
        let mass = self.desc.density * self.desc.spacing.powi(3);
        let Drops { places, speeds, .. } = &mut self.drops;
        for (place, speed) in places.iter_mut().zip(speeds) {
            *speed = (*speed + pull * STEP).clamp_length_max(FASTEST);
            *place += *speed * STEP;
        }
        for partner in &mut self.partners {
            partner.go(STEP);
        }
        self.keep_out(mass);
        for _ in 0..SWEEPS {
            self.drops.weigh();
            self.touch();
            self.drops.squeeze(&self.free, &self.leans);
            self.push_back(mass);
            self.drops.spread(&self.leans);
            self.keep_out(mass);
        }
        let Drops {
            places,
            speeds,
            before,
            ..
        } = &mut self.drops;
        let (mut fastest, mut whole) = (0.0f32, 0.0);
        for ((place, before), speed) in places.iter().zip(before).zip(speeds) {
            let most = speed.length() + LEAPS;
            *speed = ((*place - *before) / STEP).clamp_length_max(most);
            let square = speed.length_squared();
            fastest = fastest.max(square);
            whole += square;
        }
        let mean = whole / self.drops.count().max(1) as f32;
        self.drops.drag(self.desc.thickness);
        self.still = if fastest > FLICKER * FLICKER || mean > CALM * CALM {
            0.0
        } else {
            self.still + STEP
        };
    }
}

impl RigidBodies {
    pub fn add_water(&mut self, desc: &WaterDesc) -> usize {
        self.waters.push(Water {
            desc: *desc,
            drops: Drops::new(desc.most, desc.spacing),
            shores: Vec::with_capacity(desc.most * TOUCHES),
            first: Vec::with_capacity(desc.most + 1),
            partners: Vec::new(),
            free: Vec::with_capacity(desc.most),
            leans: Vec::with_capacity(desc.most),
            owed: 0.0,
            layer: 0,
            still: 0.0,
        });
        self.waters.len() - 1
    }

    pub fn fill(&mut self, water: usize, low: Vec3, high: Vec3) -> usize {
        let water = &mut self.waters[water];
        let spacing = water.desc.spacing;
        let count = ((high - low) / spacing).round().max(Vec3::ZERO).as_uvec3();
        let before = water.drops.count();
        for index in 0..count.element_product() {
            if water.drops.count() == water.desc.most {
                break;
            }
            let cell = [
                index % count.x,
                index / count.x % count.y,
                index / count.x / count.y,
            ];
            let place = low + (Vec3::from_array(cell.map(|side| side as f32)) + 0.5) * spacing;
            water.drops.add(place, Vec3::ZERO);
        }
        water.still = 0.0;
        self.changed = true;
        water.drops.count() - before
    }

    pub fn pour(&mut self, water: usize, [from, velocity]: [Vec3; 2], radius: f32, delta: f32) -> usize {
        let water = &mut self.waters[water];
        let spacing = water.desc.spacing;
        let speed = velocity.length();
        let (side, up) = velocity.normalize_or(Vec3::NEG_Y).any_orthonormal_pair();
        let wide = (radius / spacing).ceil() as i32;
        let before = water.drops.count();
        water.owed += speed * delta / spacing;
        while water.owed >= 1.0 {
            water.owed -= 1.0;
            water.layer = water.layer.wrapping_add(1);
            let (sin, cos) = (water.layer as f32 * GOLDEN).sin_cos();
            let middle = from + velocity.normalize_or_zero() * (water.owed * spacing);
            for (row, column) in
                (-wide..=wide).flat_map(|row| (-wide..=wide).map(move |column| (row, column)))
            {
                let (x, y) = (row as f32 * spacing, column as f32 * spacing);
                if x.hypot(y) > radius || water.drops.count() == water.desc.most {
                    continue;
                }
                let ahead = ((row * 5 + column * 3) as f32 * 0.618).rem_euclid(1.0) * spacing;
                let place = middle
                    + velocity.normalize_or_zero() * ahead
                    + side * (x * cos - y * sin)
                    + up * (x * sin + y * cos);
                water.drops.add(place, velocity);
            }
        }
        let poured = water.drops.count() - before;
        if poured > 0 {
            water.still = 0.0;
            self.changed = true;
        }
        poured
    }

    pub fn drain(&mut self, water: usize, mut goes: impl FnMut(Vec3) -> bool) -> usize {
        let water = &mut self.waters[water];
        let before = water.drops.count();
        water.drops.retain(|place| !goes(place));
        let gone = before - water.drops.count();
        if gone > 0 {
            water.still = 0.0;
            self.changed = true;
        }
        gone
    }

    pub fn water_drops(&self, water: usize) -> impl ExactSizeIterator<Item = Vec3> + Clone + '_ {
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        let Drops { before, places, .. } = &self.waters[water].drops;
        let both = before.iter().zip(places);
        both.map(move |(before, place)| before.lerp(*place, blend))
    }

    pub fn water_moves(&self, water: usize) -> bool {
        !self.waters[water].asleep()
    }

    pub(super) fn waters_rest(&self) -> bool {
        self.waters
            .iter()
            .all(|water| water.asleep() || water.drops.count() == 0)
    }

    pub(super) fn step_waters(&mut self) {
        for water in &mut self.waters {
            let far = water.drops.reach();
            let fastest = water.drops.speeds.iter().map(|speed| speed.length_squared());
            let ahead = fastest.fold(0.0, f32::max).sqrt() * STEP;
            let Some([low, high]) = water.bounds(far + ahead) else {
                continue;
            };
            let world = &mut self.world;
            let seen = world.query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
            let around = || seen.intersect_aabb_conservative(Aabb::new(vector(low), vector(high)));
            if water.asleep() {
                let stirred = around().any(|(_, collider)| {
                    let body = collider.parent().and_then(|body| world.bodies.get(body));
                    body.is_some_and(|body| !body.is_sleeping() && plain(body.linvel()).length() > STIRS)
                });
                if !stirred {
                    water.drops.before.clone_from(&water.drops.places);
                    continue;
                }
                water.still = 0.0;
            }
            water.drops.sort();
            water.shores.clear();
            water.partners.clear();
            for (_, collider) in around() {
                let bounds = collider.compute_aabb();
                let partner = water.partners.len() as u32;
                let before = water.shores.len();
                for (index, drop) in water.drops.places.iter().enumerate() {
                    let reach = far + (water.drops.speeds[index].length() + 0.1) * STEP;
                    let (low, high) = (plain(bounds.mins) - reach, plain(bounds.maxs) + reach);
                    if drop.cmplt(low).any()
                        || drop.cmpgt(high).any()
                        || water.shores.len() == water.shores.capacity()
                    {
                        continue;
                    }
                    if let Some((place, normal)) = nearest(collider, *drop, reach) {
                        water.shores.push(Shore {
                            drop: index as u32,
                            partner,
                            place,
                            normal,
                        });
                    }
                }
                if water.shores.len() > before {
                    water.partners.push(Partner::of(collider.parent(), &world.bodies));
                }
            }
            water.shores.sort_unstable_by_key(|shore| shore.drop);
            water.first.clear();
            let mut next = 0;
            for index in 0..=water.drops.count() as u32 {
                while next < water.shores.len() && water.shores[next].drop < index {
                    next += 1;
                }
                water.first.push(next as u32);
            }
            let Water {
                shores, first, drops, ..
            } = water;
            let behind = |one: usize, place: Vec3| {
                let [from, to] = [first[one], first[one + 1]].map(|end| end as usize);
                shores[from..to]
                    .iter()
                    .any(|shore| (place - shore.place).dot(shore.normal) < 0.0)
            };
            drops.meet(|[one, two], [here, there]| behind(one, there) || behind(two, here));
            water.step(self.pull);
            let stirs = water.still == 0.0;
            for partner in &water.partners {
                partner.hand_over(&mut world.bodies, stirs, &mut self.changed);
            }
        }
    }

    pub(super) fn shift_waters(&mut self, way: Vec3) {
        for water in &mut self.waters {
            let Drops { places, before, .. } = &mut water.drops;
            places.iter_mut().chain(before).for_each(|place| *place -= way);
        }
    }
}

#[cfg(test)]
mod tests;
