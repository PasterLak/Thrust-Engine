use crate::cascades::{Eye, Volume};
use crate::floating::Fire;
use crate::lamp_shadows::LampShadows;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result, Slots};
use thrust_scene::{Lamp, LightSource};

pub(crate) const LAMPS: usize = 64;
pub const CELLS: [usize; 3] = [16, 9, 16];
const NEAR: f32 = 0.5;
const FAR: f32 = 120.0;
const EMPTY: u8 = 255;
const BRIGHTNESS: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
const LIT: f32 = 0.22;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct LampData {
    pub places: [[f32; 4]; LAMPS],
    pub colors: [[f32; 4]; LAMPS],
    pub cones: [[f32; 4]; LAMPS],
    pub shades: [[f32; 4]; LAMPS],
}

pub(crate) struct Lamps {
    sources: Vec<Lamp>,
    first: usize,
    steady: usize,
    slots: Slots,
    near: Vec<(f32, u32)>,
    counts: Vec<u8>,
    pub cells: Vec<u8>,
    pub data: LampData,
    pub shown: usize,
    per_cell: usize,
}

pub(crate) fn slices() -> [f32; 2] {
    let scale = CELLS[2] as f32 / (FAR / NEAR).log2();
    [scale, -NEAR.log2() * scale]
}

fn unknown() -> Error {
    Error::new("render.unknown", "unknown lamp")
}

fn dark() -> Lamp {
    Lamp {
        color: Vec3::ZERO,
        ..Lamp::default()
    }
}

fn by_night(light: &LightSource) -> Lamp {
    Lamp {
        position: light.position.into(),
        radius: light.radius,
        color: light.color.into(),
        night_only: true,
        ..Lamp::default()
    }
}

fn beam(lamp: &Lamp) -> (f32, [f32; 4], f32) {
    let cone = |direction: Vec3, edge: f32| direction.normalize_or(Vec3::NEG_Y).extend(edge).to_array();
    if let Some(panel) = lamp.panel {
        let area = panel.size[0] * panel.size[1];
        return (area, cone(panel.direction, 0.0), 1.0);
    }
    let Some(spot) = lamp.spot else {
        return (1.0, [0.0, 0.0, 0.0, -1.0], 1.0);
    };
    let edge = spot.outer.clamp(0.01, 3.1).cos();
    let sharpness = 1.0 / (spot.inner.clamp(0.0, 3.0).cos() - edge).max(1e-3);
    (1.0, cone(spot.direction, edge), sharpness)
}

pub(crate) fn power(lamp: &Lamp, night: f32) -> f32 {
    let shown = if lamp.night_only { night } else { 1.0 };
    lamp.color.dot(BRIGHTNESS) * beam(lamp).0 * shown
}

fn reached(lamps: &[Lamp], place: Vec3, night: f32) -> Vec3 {
    let shares = lamps.iter().map(|lamp| {
        let squared = lamp.position.distance_squared(place);
        let ratio = squared / (lamp.radius * lamp.radius);
        let window = (1.0 - ratio * ratio).max(0.0);
        let shown = if lamp.night_only { night } else { 1.0 };
        lamp.color * (beam(lamp).0 * shown * window * window / (squared + 1.5))
    });
    shares.sum()
}

impl Lamps {
    pub fn shift(&mut self, way: Vec3) {
        for lamp in &mut self.sources {
            lamp.position -= way;
        }
    }

    pub fn new(lights: &[LightSource], lamps: &[Lamp], room: usize, fires: usize, per_cell: u32) -> Self {
        let per_cell = per_cell as usize;
        let cells = CELLS.iter().product::<usize>();
        let steady = lights.iter().map(by_night).chain(lamps.iter().copied());
        let loaded = lights.len() + lamps.len();
        Self {
            near: Vec::with_capacity(loaded + room + fires),
            sources: steady.chain(std::iter::repeat_n(dark(), room + fires)).collect(),
            steady: loaded + room,
            slots: Slots::new(lamps.len(), room),
            first: lights.len(),
            counts: vec![0; cells],
            cells: vec![EMPTY; cells * per_cell],
            data: LampData::zeroed(),
            shown: 0,
            per_cell,
        }
    }

    pub fn set(&mut self, lamp: usize, look: &Lamp) -> Result<()> {
        let place = self.slots.place(lamp).ok_or_else(unknown)?;
        let source = self.sources[self.first..self.steady].get_mut(place);
        *source.ok_or_else(unknown)? = *look;
        Ok(())
    }

    pub fn add(&mut self, look: &Lamp) -> Result<usize> {
        let taken = self.slots.take();
        let (slot, id) = taken.ok_or_else(|| Error::new("render.room", "no room for another lamp"))?;
        self.sources[self.first + self.slots.first() + slot] = *look;
        Ok(id)
    }

    pub fn remove(&mut self, lamp: usize) -> Result<()> {
        let slot = self.slots.find(lamp).ok_or_else(unknown)?;
        self.sources[self.first + self.slots.first() + slot] = dark();
        self.slots.give(slot);
        Ok(())
    }

    pub fn burn(&mut self, fires: impl Iterator<Item = Fire>) {
        for (lamp, fire) in self.sources[self.steady..].iter_mut().zip(fires) {
            (lamp.position, lamp.radius, lamp.color) = (fire.place, fire.radius.max(0.01), fire.color);
        }
    }

    pub fn steady(&self) -> &[Lamp] {
        &self.sources[..self.steady]
    }

    pub fn source(&self, index: u32) -> &Lamp {
        &self.sources[index as usize]
    }

    pub fn glow_at(&self, place: Vec3, night: f32) -> Vec3 {
        reached(&self.sources, place, night)
    }

    pub fn level(&self, place: Vec3, night: f32) -> f32 {
        reached(self.steady(), place, night).dot(BRIGHTNESS) * LIT
    }

    pub fn assign(&mut self, eye: &Eye, volume: &Volume, night: f32, shadows: &LampShadows) {
        self.near.clear();
        for (index, lamp) in self.sources.iter().enumerate() {
            let place = lamp.position;
            if lamp.color.max_element() <= 0.0 || lamp.night_only && night <= 0.0 {
                continue;
            }
            if volume.touches(place, lamp.radius) {
                self.near.push((place.distance_squared(eye.place), index as u32));
            }
        }
        self.near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        self.near.truncate(LAMPS);
        self.counts.fill(0);
        self.cells.fill(EMPTY);
        self.shown = self.near.len();
        for slot in 0..self.near.len() {
            let lamp = self.sources[self.near[slot].1 as usize];
            let (strength, cone, sharpness) = beam(&lamp);
            let shown = if lamp.night_only { night } else { 1.0 };
            self.data.places[slot] = lamp.position.extend(lamp.radius).to_array();
            self.data.colors[slot] = (lamp.color * (strength * shown)).extend(sharpness).to_array();
            self.data.cones[slot] = cone;
            self.data.shades[slot] = shadows.data(self, self.near[slot].1);
            self.mark(eye, lamp.position - eye.place, lamp.radius, slot as u8);
        }
    }

    fn mark(&mut self, eye: &Eye, offset: Vec3, radius: f32, lamp: u8) {
        let depth = offset.dot(eye.forward);
        let [scale, bias] = slices();
        let slice =
            |depth: f32| ((depth.max(0.01).log2() * scale + bias).max(0.0) as usize).min(CELLS[2] - 1);
        let depths = slice(depth - radius)..=slice(depth + radius);
        for z in depths {
            let start = if z == 0 {
                0.01
            } else {
                ((z as f32 - bias) / scale).exp2()
            };
            let end = if z + 1 == CELLS[2] {
                f32::INFINITY
            } else {
                ((z as f32 + 1.0 - bias) / scale).exp2()
            };
            let (from, to) = (start.max(depth - radius), end.min(depth + radius).max(start));
            let span = |axis: Vec3, center: f32, tan: f32, count: usize| {
                let along = offset.dot(axis) - depth * center;
                let radius = radius * (1.0 + center * center).sqrt();
                let edge = |value: f32| {
                    let depth = if value < 0.0 { from } else { to };
                    value / (depth.max(0.01) * tan) * 0.5 + 0.5
                };
                let far_edge = |value: f32| {
                    let depth = if value > 0.0 { from } else { to };
                    value / (depth.max(0.01) * tan) * 0.5 + 0.5
                };
                let low = (edge(along - radius) * count as f32).floor().max(0.0);
                let high = (far_edge(along + radius) * count as f32).floor();
                low as usize..(high.max(-1.0) as isize + 1).clamp(0, count as isize) as usize
            };
            for y in span(eye.up, eye.center[1], eye.tan[1], CELLS[1]) {
                for x in span(eye.right, eye.center[0], eye.tan[0], CELLS[0]) {
                    let column = x + z * CELLS[0];
                    let width = CELLS[0] * CELLS[2];
                    let count = &mut self.counts[y * width + column];
                    let used = usize::from(*count);
                    if used < self.per_cell {
                        let row = y + used / 4 * CELLS[1];
                        self.cells[(row * width + column) * 4 + used % 4] = lamp;
                        *count += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lit_point_finds_its_lamp() {
        check([2.0, 1.0, -9.0], 3.0);
    }

    #[test]
    fn lamps_behind_the_last_slice_are_found() {
        check([90.0, 40.0, -200.0], 30.0);
    }

    #[test]
    fn lamps_come_and_go_while_the_scene_runs() {
        let light = |x: f32| LightSource {
            position: [x, 0.0, 0.0],
            radius: 5.0,
            color: [1.0; 3],
        };
        let lamp = |x: f32| Lamp {
            position: Vec3::X * x,
            radius: 5.0,
            color: Vec3::ONE,
            ..Lamp::default()
        };
        let mut lamps = Lamps::new(&[light(0.0)], &[lamp(100.0)], 2, 1, 4);
        let level = |lamps: &Lamps, x: f32| lamps.level(Vec3::X * x, 1.0);
        let first = lamps.add(&lamp(200.0)).unwrap();
        let second = lamps.add(&lamp(300.0)).unwrap();
        assert_eq!(lamps.add(&lamp(0.0)).unwrap_err().code, "render.room");
        assert!([0.0, 100.0, 200.0, 300.0].iter().all(|x| level(&lamps, *x) > 0.0));
        lamps.set(first, &lamp(400.0)).unwrap();
        assert!(level(&lamps, 200.0) == 0.0 && level(&lamps, 400.0) > 0.0);
        lamps.remove(first).unwrap();
        assert!(level(&lamps, 400.0) == 0.0 && level(&lamps, 300.0) > 0.0);
        let third = lamps.add(&lamp(500.0)).unwrap();
        assert!(lamps.set(first, &lamp(0.0)).is_err() && lamps.remove(first).is_err());
        assert!(lamps.remove(0).is_err() && lamps.set(0, &lamp(600.0)).is_ok());
        assert!(level(&lamps, 500.0) > 0.0 && level(&lamps, 600.0) > 0.0);
        assert!(lamps.remove(second).is_ok() && lamps.remove(third).is_ok());
    }

    fn check(position: [f32; 3], radius: f32) {
        let eye = Eye {
            place: Vec3::ZERO,
            right: Vec3::X,
            up: Vec3::Y,
            forward: Vec3::NEG_Z,
            tan: [0.9, 0.5],
            center: [0.3, -0.1],
        };
        let lamp = LightSource {
            position,
            radius,
            color: [1.0; 3],
        };
        let mut lamps = Lamps::new(&[lamp], &[], 0, 0, 4);
        lamps.assign(&eye, &eye.volume(), 1.0, &LampShadows::new(0));
        let [scale, bias] = slices();
        let mut found = 0;
        for step in 0..4000 {
            let part = |stride: usize| (step * stride % 101) as f32 / 50.5 - 1.0;
            let offset = Vec3::new(part(31), part(17), part(53)) * radius;
            let point = Vec3::from(lamp.position) + offset;
            let x = (point.x / -point.z - eye.center[0]) / eye.tan[0];
            let y = (point.y / -point.z - eye.center[1]) / eye.tan[1];
            if offset.length() > radius || x.abs() >= 1.0 || y.abs() >= 1.0 {
                continue;
            }
            let z = (((-point.z).log2() * scale + bias).max(0.0) as usize).min(CELLS[2] - 1);
            let column = ((x * 0.5 + 0.5) * 16.0) as usize + z * CELLS[0];
            let row = ((y * 0.5 + 0.5) * 9.0) as usize;
            assert_eq!(
                lamps.cells[(row * CELLS[0] * CELLS[2] + column) * 4],
                0,
                "{point}"
            );
            found += 1;
        }
        assert!(found > 1000);
    }
}
