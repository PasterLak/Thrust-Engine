use super::shores::Knot;
use super::surface::{Faces, Surface};
use super::{RigidBodies, STEP, STIRS};
use thrust_core::math::Vec3;

const HARDEST: f32 = 2.0;

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Sheet {
    key: u64,
    turn: u32,
    cells: [usize; 2],
    places: Vec<Vec3>,
    speeds: Vec<Vec3>,
    pushes: Vec<Vec3>,
    soaked: Vec<f32>,
    edges: [Vec3; 2],
    fastest: f32,
    steps: u32,
    touched: bool,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Sheets {
    list: Vec<Sheet>,
    turn: u32,
}

impl Sheet {
    fn measure(&mut self) {
        let places = || self.places.iter().copied();
        self.edges = [
            places().fold(Vec3::INFINITY, Vec3::min),
            places().fold(Vec3::NEG_INFINITY, Vec3::max),
        ];
    }

    pub fn surface(&self) -> Surface<'_> {
        Surface {
            faces: Faces::Grid(self.cells),
            places: &self.places,
            edges: self.edges,
            fastest: self.fastest,
        }
    }

    pub fn speeds(&self) -> &[Vec3] {
        &self.speeds
    }

    pub fn feel(&mut self, knot: &Knot, mass: f32) {
        self.touched = true;
        for (corner, part) in knot.corners.iter().zip(knot.parts.to_array()) {
            self.pushes[*corner as usize] += knot.push * part;
            self.soaked[*corner as usize] += mass * part;
        }
    }
}

impl Sheets {
    fn fresh(&self, sheet: &Sheet) -> bool {
        self.turn.wrapping_sub(sheet.turn) <= 1
    }

    pub fn begin(&mut self) {
        self.turn = self.turn.wrapping_add(1);
    }

    pub fn iter(&self) -> impl Iterator<Item = (usize, &Sheet)> {
        let list = self.list.iter().enumerate();
        list.filter(|(_, sheet)| self.fresh(sheet))
    }

    pub fn at(&mut self, index: usize) -> &mut Sheet {
        &mut self.list[index]
    }

    pub fn stir(&self, [low, high]: [Vec3; 2]) -> bool {
        self.iter()
            .any(|(_, sheet)| sheet.fastest > STIRS && sheet.surface().meets([low, high], 0.0))
    }

    pub fn count_step(&mut self) {
        self.list.iter_mut().for_each(|sheet| sheet.steps += 1);
    }

    pub fn go(&mut self) {
        for sheet in &mut self.list {
            for (place, speed) in sheet.places.iter_mut().zip(&sheet.speeds) {
                *place += *speed * STEP;
            }
            let ahead = Vec3::splat(sheet.fastest * STEP);
            sheet.edges = [sheet.edges[0] - ahead, sheet.edges[1] + ahead];
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        for sheet in &mut self.list {
            sheet
                .places
                .iter_mut()
                .chain(&mut sheet.edges)
                .for_each(|place| *place -= way);
        }
    }
}

impl RigidBodies {
    pub(crate) fn has_water(&self) -> bool {
        !self.waters.list.is_empty()
    }

    pub(crate) fn soak(&mut self, key: u64, mass: f32, pulls: &mut [Vec3], light: &mut [f32]) -> bool {
        let Some(sheet) = self.waters.sheets.list.iter_mut().find(|sheet| sheet.key == key) else {
            return false;
        };
        if sheet.steps == 0 || sheet.pushes.len() != pulls.len() {
            return false;
        }
        let steps = std::mem::take(&mut sheet.steps) as f32;
        let time = steps * STEP;
        let lists = pulls
            .iter_mut()
            .zip(light)
            .zip(sheet.pushes.iter().zip(&sheet.soaked));
        for ((pull, light), (push, soaked)) in lists {
            let heavy = mass + soaked / steps;
            *light = mass / heavy;
            *pull = *push / (time * (heavy + push.length() / HARDEST));
        }
        sheet.pushes.fill(Vec3::ZERO);
        sheet.soaked.fill(0.0);
        std::mem::take(&mut sheet.touched)
    }

    pub(crate) fn leave(&mut self, key: u64, cells: [usize; 2], places: &[Vec3], speeds: Option<&[Vec3]>) {
        let sheets = &mut self.waters.sheets;
        let turn = sheets.turn;
        let known = sheets.list.iter().position(|sheet| sheet.key == key);
        let spare = || sheets.list.iter().position(|sheet| !sheets.fresh(sheet));
        let index = known.or_else(spare).unwrap_or(sheets.list.len());
        if index == sheets.list.len() {
            sheets.list.push(Sheet {
                key,
                turn,
                cells,
                places: Vec::with_capacity(places.len()),
                speeds: Vec::with_capacity(places.len()),
                pushes: Vec::new(),
                soaked: Vec::new(),
                edges: [Vec3::ZERO; 2],
                fastest: 0.0,
                steps: 0,
                touched: false,
            });
        }
        let sheet = &mut sheets.list[index];
        if sheet.key != key || sheet.pushes.len() != places.len() {
            sheet.pushes.clear();
            sheet.pushes.resize(places.len(), Vec3::ZERO);
            sheet.soaked.clear();
            sheet.soaked.resize(places.len(), 0.0);
            (sheet.steps, sheet.touched) = (0, false);
        }
        (sheet.key, sheet.turn, sheet.cells) = (key, turn, cells);
        sheet.places.clear();
        sheet.places.extend_from_slice(places);
        sheet.speeds.clear();
        match speeds {
            Some(speeds) => sheet.speeds.extend_from_slice(speeds),
            None => sheet.speeds.resize(places.len(), Vec3::ZERO),
        }
        let speeds = sheet.speeds.iter().map(|speed| speed.length_squared());
        sheet.fastest = speeds.fold(0.0, f32::max).sqrt();
        sheet.measure();
    }
}
