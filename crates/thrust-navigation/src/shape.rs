use thrust_core::math::{DVec3, IVec2, dvec3};
use thrust_core::world::Shift;

pub const AREAS: usize = 16;
pub const BLOCKED: u8 = 0;
pub const GROUND: u8 = 1;
pub const WIDEST: u32 = 128;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub radius: f32,
    pub height: f32,
    pub step: f32,
    pub slope: f32,
    pub cell: f32,
    pub tile: u32,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            radius: 0.3,
            height: 1.8,
            step: 0.35,
            slope: 0.8,
            cell: 0.15,
            tile: 64,
        }
    }
}

impl Shape {
    pub fn valid(&self) -> bool {
        self.cell > 0.0
            && self.radius >= 0.0
            && self.radius < self.cell * 32.0
            && self.height > 0.0
            && self.step >= 0.0
            && (8..=WIDEST).contains(&self.tile)
    }

    pub(crate) fn margin(&self) -> usize {
        (self.radius / self.cell + 0.5).ceil() as usize + 1
    }

    pub(crate) fn tile_size(&self) -> f64 {
        f64::from(self.cell) * f64::from(self.tile)
    }

    pub(crate) fn tile_of(&self, home: DVec3) -> IVec2 {
        let size = self.tile_size();
        IVec2::new((home.x / size).floor() as i32, (home.z / size).floor() as i32)
    }

    pub(crate) fn corner(&self, tile: IVec2) -> DVec3 {
        let size = self.tile_size();
        dvec3(f64::from(tile.x) * size, 0.0, f64::from(tile.y) * size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs([f32; AREAS]);

impl Default for Costs {
    fn default() -> Self {
        let mut costs = [1.0; AREAS];
        costs[BLOCKED as usize] = f32::INFINITY;
        Self(costs)
    }
}

impl Costs {
    pub fn with(mut self, area: u8, factor: Option<f32>) -> Self {
        if area != BLOCKED && usize::from(area) < AREAS {
            self.0[usize::from(area)] = factor.map_or(f32::INFINITY, |factor| factor.max(0.01));
        }
        self
    }

    pub(crate) fn of(&self, area: u8) -> f32 {
        self.0[usize::from(area) % AREAS]
    }

    pub(crate) fn least(&self) -> f32 {
        self.0.iter().copied().fold(1.0, f32::min)
    }
}

pub(crate) fn moved(base: &mut DVec3, shift: Shift) {
    *base += shift.0.as_dvec3() * thrust_core::world::CELL;
}
