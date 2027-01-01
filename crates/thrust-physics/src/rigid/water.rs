mod drops;
#[cfg(feature = "bytes")]
mod keeping;
mod shares;
mod sheets;
mod shores;
mod skin;
pub(super) mod surface;

use super::cores::Crew;
use super::soft::touch::Partner;
use super::{RigidBodies, STEP};
use drops::Drops;
use sheets::Sheets;
use shores::{Coast, Knot, Shore, TOUCHES, Things};
use thrust_core::math::Vec3;

pub use skin::{Skin, SkinDesc};

const SWEEPS: usize = 3;
const FASTEST: f32 = 12.0;
const CALM: f32 = 0.08;
const FLICKER: f32 = 0.3;
const PATIENCE: f32 = 1.0;
const STIRS: f32 = 0.1;
const LEAPS: f32 = 0.4;
const SHEAR: f32 = 0.1;
const GOLDEN: f32 = 2.4;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct WaterDesc {
    pub spacing: f32,
    pub most: usize,
    pub density: f32,
    pub thickness: f32,
    pub friction: f32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Waters {
    list: Vec<Water>,
    sheets: Sheets,
}

#[cfg_attr(
    feature = "bytes",
    derive(serde::Serialize, serde::Deserialize),
    serde(into = "keeping::Kept", try_from = "keeping::Kept")
)]
pub(super) struct Water {
    desc: WaterDesc,
    drops: Drops,
    shores: Vec<Shore>,
    knots: Vec<Knot>,
    coasts: Vec<Coast>,
    used: Vec<bool>,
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

impl Clone for Water {
    fn clone(&self) -> Self {
        let mut water = Self::with(&self.desc, self.drops.empty_like(self.desc.most));
        water.drops.places.extend(&self.drops.places);
        water.drops.before.extend(&self.drops.before);
        water.drops.speeds.extend(&self.drops.speeds);
        (water.owed, water.layer, water.still) = (self.owed, self.layer, self.still);
        water
    }
}

impl Water {
    fn new(desc: &WaterDesc) -> Self {
        Self::with(desc, Drops::new(desc.most, desc.spacing))
    }

    fn with(desc: &WaterDesc, drops: Drops) -> Self {
        Self {
            desc: *desc,
            coasts: drops.shares.iter().map(|_| Coast::new(drops.each)).collect(),
            knots: Vec::new(),
            used: Vec::new(),
            drops,
            shores: Vec::with_capacity(desc.most * TOUCHES),
            first: Vec::with_capacity(desc.most + 1),
            partners: Vec::new(),
            free: Vec::with_capacity(desc.most),
            leans: Vec::with_capacity(desc.most),
            owed: 0.0,
            layer: 0,
            still: 0.0,
        }
    }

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
            if (!partner.moves() && shore.knot.is_none()) || self.drops.press[index] == 0.0 {
                continue;
            }
            let place = self.drops.places[index];
            let gap = (place - shore.place - partner.gone(place)).dot(shore.normal);
            let [_, steep] = self.drops.wall(gap.max(0.0));
            let impulse = shore.normal * (-steep * self.drops.press[index] * much);
            match shore.knot {
                Some(knot) => self.knots[knot as usize].push += impulse,
                None => partner.shove(place, impulse, STEP),
            }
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
            let knot = shore.knot.map(|knot| &mut self.knots[knot as usize]);
            let (flow, friction) = match &knot {
                Some(knot) => (knot.flow, self.desc.friction.max(SHEAR)),
                None => (partner.speed(*place), self.desc.friction),
            };
            let slid = *place - self.drops.before[index] - flow * STEP;
            let slid = slid - shore.normal * slid.dot(shore.normal);
            let light = 1.0 / mass;
            let share = light / (light + partner.give(*place, shore.normal));
            let push = shore.normal * (deep * share) - slid * friction;
            *place += push;
            let impulse = push * (-mass / STEP);
            match knot {
                Some(knot) => knot.push += impulse,
                None => partner.shove(*place, impulse, STEP),
            }
        }
    }

    fn look(&mut self, things: &Things<'_>, crew: &Crew) {
        self.drops.sort();
        self.drops.deal();
        things.partners(&mut self.partners);
        for (coast, share) in self.coasts.iter_mut().zip(&self.drops.shares) {
            coast.takes(share.from, share.until);
        }
        let drops = &self.drops;
        crew.each(&mut self.coasts[..drops.busy], |coast| coast.find(drops, things));
        self.shores.clear();
        self.knots.clear();
        for coast in &self.coasts[..self.drops.busy] {
            coast.join(&mut self.shores, &mut self.knots);
        }
        self.used.clear();
        self.used.resize(self.partners.len(), false);
        self.first.clear();
        let mut next = 0;
        for index in 0..=self.drops.count() as u32 {
            while next < self.shores.len() && self.shores[next].drop < index {
                self.used[self.shores[next].partner as usize] = true;
                next += 1;
            }
            self.first.push(next as u32);
        }
        let (shores, first) = (&self.shores, &self.first);
        let behind = |one: usize, place: Vec3| {
            let [from, to] = [first[one], first[one + 1]].map(|end| end as usize);
            let near = shores[from..to].iter();
            near.into_iter()
                .any(|shore| (place - shore.place).dot(shore.normal) < 0.0)
        };
        self.drops.meet(crew, |[one, two], [here, there]| {
            behind(one, there) || behind(two, here)
        });
    }

    fn step(&mut self, pull: Vec3, crew: &Crew) {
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
            self.drops.weigh(crew);
            self.touch();
            self.drops.squeeze(&self.free, &self.leans);
            self.push_back(mass);
            self.drops.spread(crew, &self.leans);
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
        self.drops.drag(crew, self.desc.thickness);
        self.still = if fastest > FLICKER * FLICKER || mean > CALM * CALM {
            0.0
        } else {
            self.still + STEP
        };
    }
}

impl RigidBodies {
    pub fn add_water(&mut self, desc: &WaterDesc) -> usize {
        self.waters.list.push(Water::new(desc));
        self.waters.list.len() - 1
    }

    pub fn fill(&mut self, water: usize, low: Vec3, high: Vec3) -> usize {
        let water = &mut self.waters.list[water];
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
        let water = &mut self.waters.list[water];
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
        let water = &mut self.waters.list[water];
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
        let Drops { before, places, .. } = &self.waters.list[water].drops;
        let both = before.iter().zip(places);
        both.map(move |(before, place)| before.lerp(*place, blend))
    }

    pub fn water_moves(&self, water: usize) -> bool {
        !self.waters.list[water].asleep()
    }

    pub(super) fn waters_rest(&self) -> bool {
        let Waters { list, sheets } = &self.waters;
        list.iter().all(|water| {
            let bounds = water.bounds(water.drops.reach());
            bounds.is_none_or(|edges| water.asleep() && !sheets.stir(edges))
        })
    }

    pub(super) fn wake_waters(&mut self) {
        self.waters.list.iter_mut().for_each(|water| water.still = 0.0);
    }

    pub(super) fn begin_waters(&mut self) {
        self.waters.sheets.begin();
    }

    pub(super) fn step_waters(&mut self) {
        let Waters { mut list, mut sheets } = std::mem::take(&mut self.waters);
        let mut counts = list.iter().all(|water| water.drops.count() == 0);
        for water in &mut list {
            let far = water.drops.reach();
            let fastest = water.drops.speeds.iter().map(|speed| speed.length_squared());
            let ahead = fastest.fold(0.0, f32::max).sqrt() * STEP;
            let Some(edges) = water.bounds(far + ahead) else {
                continue;
            };
            let things = Things {
                world: &self.world,
                fields: &self.fields,
                softs: &self.softs,
                sheets: &sheets,
                edges,
            };
            if water.asleep() {
                if !things.stir(STIRS) {
                    water.drops.before.clone_from(&water.drops.places);
                    continue;
                }
                water.still = 0.0;
            }
            counts = true;
            water.look(&things, &self.crew);
            water.step(self.pull, &self.crew);
            let stirs = water.still == 0.0;
            let mass = water.desc.density * water.desc.spacing.powi(3);
            for knot in &water.knots {
                sheets
                    .at(knot.sheet as usize)
                    .feel(knot, if knot.near { mass } else { 0.0 });
            }
            let solid = water.partners.len() - 1 - self.softs.len();
            for (index, partner) in water.partners.iter().enumerate() {
                if !water.used[index] {
                    continue;
                }
                match index.checked_sub(solid).and_then(|soft| self.softs.get_mut(soft)) {
                    Some(soft) => soft.hand_over(partner, stirs, &mut self.changed),
                    None => partner.hand_over(&mut self.world.bodies, stirs, &mut self.changed),
                }
            }
        }
        sheets.go();
        if counts {
            sheets.count_step();
        }
        self.waters = Waters { list, sheets };
    }

    pub(super) fn shift_waters(&mut self, way: Vec3) {
        self.waters.sheets.shift(way);
        for water in &mut self.waters.list {
            let Drops { places, before, .. } = &mut water.drops;
            places.iter_mut().chain(before).for_each(|place| *place -= way);
        }
    }
}

#[cfg(test)]
mod bowls;
#[cfg(test)]
mod tests;
