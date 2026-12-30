use crate::cascades::{Eye, Volume};
use crate::lamps::{Lamps, power};
use crate::probe::FACES;
use thrust_core::math::{Mat4, Vec3};
use thrust_scene::Lamp;

pub(crate) const FRESH_FACES: usize = 4;
const BORDER: f32 = 1.03;
const NEAREST: f32 = 0.04;
const HALF_CORNER: f32 = 0.9553;
const LOYALTY: f32 = 1.5;
const SMALLEST: f32 = 0.01;
const AXES: [Vec3; FACES] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];

#[derive(Clone, Copy)]
struct Slot {
    lamp: u32,
    face: usize,
    place: Vec3,
    radius: f32,
    ready: bool,
    stale: bool,
    waited: u32,
    volume: Volume,
}

#[derive(Clone, Copy)]
pub(crate) struct FreshFace {
    pub layer: usize,
    pub matrix: Mat4,
    pub volume: Volume,
}

pub(crate) struct LampShadows {
    slots: Vec<Option<Slot>>,
    ranked: Vec<(f32, u32)>,
    pub fresh: Vec<FreshFace>,
}

fn near(lamp: &Lamp) -> f32 {
    lamp.clearance.max(NEAREST).min(lamp.radius * 0.5)
}

fn faces(lamp: &Lamp) -> impl Iterator<Item = usize> + use<> {
    let (toward, reach) = match (lamp.panel, lamp.spot) {
        (Some(panel), _) => (panel.direction, std::f32::consts::FRAC_PI_2),
        (_, Some(spot)) => (spot.direction, spot.outer.clamp(0.01, 3.1)),
        _ => (Vec3::Y, std::f32::consts::PI),
    };
    let toward = toward.normalize_or(Vec3::NEG_Y);
    let widest = (reach + HALF_CORNER).min(std::f32::consts::PI);
    (0..FACES).filter(move |face| {
        let angle = AXES[*face].dot(toward).clamp(-1.0, 1.0).acos();
        angle < widest || widest >= std::f32::consts::PI
    })
}

impl LampShadows {
    pub fn new(layers: u32) -> Self {
        Self {
            slots: vec![None; layers as usize],
            ranked: Vec::with_capacity(64),
            fresh: Vec::with_capacity(FRESH_FACES),
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        for slot in self.slots.iter_mut().flatten() {
            slot.place -= way;
            slot.volume.shift(way);
        }
    }

    pub fn update(
        &mut self,
        lamps: &Lamps,
        eye: Vec3,
        volume: &Volume,
        night: f32,
        stirred: Option<&[[f32; 4]]>,
    ) {
        self.fresh.clear();
        if self.slots.is_empty() {
            return;
        }
        self.rank(lamps, eye, volume, night);
        self.assign(lamps);
        for slot in self.slots.iter_mut().flatten() {
            slot.waited += 1;
            slot.stale |= stirred.is_none_or(|spheres| {
                let mut spheres = spheres.iter();
                spheres.any(|[x, y, z, radius]| slot.volume.touches(Vec3::new(*x, *y, *z), *radius))
            });
        }
        for _ in 0..FRESH_FACES {
            let waiting = self.slots.iter_mut().enumerate().filter_map(|(layer, slot)| {
                let slot = slot.as_mut().filter(|slot| slot.stale)?;
                Some((layer, slot))
            });
            let Some((layer, slot)) = waiting.max_by_key(|(_, slot)| (!slot.ready, slot.waited)) else {
                break;
            };
            (slot.ready, slot.stale, slot.waited) = (true, false, 0);
            let lamp = lamps.source(slot.lamp);
            let eye = Eye::face(slot.place, slot.face, BORDER);
            self.fresh.push(FreshFace {
                layer,
                matrix: eye.matrix(near(lamp), slot.radius),
                volume: slot.volume,
            });
        }
    }

    fn rank(&mut self, lamps: &Lamps, eye: Vec3, volume: &Volume, night: f32) {
        self.ranked.clear();
        for (index, lamp) in lamps.steady().iter().enumerate() {
            let strength = power(lamp, night);
            if strength <= 0.0 || !volume.touches(lamp.position, lamp.radius) {
                continue;
            }
            let index = index as u32;
            let held = self.slots.iter().flatten().any(|slot| slot.lamp == index);
            let loyalty = if held { LOYALTY } else { 1.0 };
            let score = strength * loyalty / (lamp.position.distance_squared(eye) + 1.0);
            if self.ranked.len() < self.ranked.capacity() {
                self.ranked.push((score, index));
            }
        }
        self.ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let mut room = self.slots.len();
        self.ranked.retain(|(_, index)| {
            let needed = faces(lamps.source(*index)).count();
            let fits = needed <= room;
            room -= if fits { needed } else { 0 };
            fits
        });
    }

    fn assign(&mut self, lamps: &Lamps) {
        for entry in &mut self.slots {
            let kept = entry.is_some_and(|slot| {
                let lamp = lamps.source(slot.lamp);
                self.ranked.iter().any(|(_, index)| *index == slot.lamp)
                    && (lamp.position, lamp.radius) == (slot.place, slot.radius)
                    && faces(lamp).any(|face| face == slot.face)
            });
            if !kept {
                *entry = None;
            }
        }
        for (_, index) in &self.ranked {
            let lamp = lamps.source(*index);
            for face in faces(lamp) {
                let held = |slot: &Slot| (slot.lamp, slot.face) == (*index, face);
                if self.slots.iter().flatten().any(held) {
                    continue;
                }
                let Some(free) = self.slots.iter_mut().find(|slot| slot.is_none()) else {
                    return;
                };
                let eye = Eye::face(lamp.position, face, BORDER);
                *free = Some(Slot {
                    lamp: *index,
                    face,
                    place: lamp.position,
                    radius: lamp.radius,
                    ready: false,
                    stale: true,
                    waited: 0,
                    volume: eye.volume().casting(SMALLEST, lamp.radius),
                });
            }
        }
    }

    pub fn data(&self, lamps: &Lamps, index: u32) -> [f32; 4] {
        let mut codes = [0.0; 2];
        for (layer, slot) in self.slots.iter().enumerate() {
            if let Some(slot) = slot.filter(|slot| slot.lamp == index && slot.ready) {
                codes[slot.face / 3] += (layer + 1) as f32 * 128f32.powi(slot.face as i32 % 3);
            }
        }
        let lamp = lamps.source(index);
        let size = lamp
            .panel
            .map_or(lamp.bulb * 2.0, |panel| panel.size[0].max(panel.size[1]));
        [codes[0], codes[1], near(lamp), (size * 0.03).clamp(0.004, 0.04)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_scene::{Panel, Spot};

    fn panel(place: Vec3) -> Lamp {
        Lamp {
            position: place,
            radius: 9.0,
            color: Vec3::ONE,
            panel: Some(Panel {
                direction: Vec3::NEG_Y,
                up: Vec3::Z,
                size: [1.0; 2],
            }),
            ..Lamp::default()
        }
    }

    #[test]
    fn a_lamp_takes_only_the_faces_it_shines_on() {
        assert_eq!(faces(&Lamp::default()).count(), 6);
        assert!(faces(&panel(Vec3::ZERO)).eq([0, 1, 3, 4, 5]));
        let spot = Lamp {
            spot: Some(Spot {
                direction: Vec3::NEG_Y,
                up: Vec3::Z,
                inner: 0.2,
                outer: 0.5,
                cookie: None,
            }),
            ..Lamp::default()
        };
        assert!(faces(&spot).eq([3]));
    }

    #[test]
    fn faces_rest_until_something_moves_in_them() {
        let lamps = Lamps::new(&[], &[panel(Vec3::ZERO), panel(Vec3::X * 40.0)], 0, 0, 4);
        let eye = Eye::face(Vec3::new(20.0, 0.0, 60.0), 5, 1.0);
        let mut shadows = LampShadows::new(6);
        let mut update = |stirred: Option<&[[f32; 4]]>| {
            shadows.update(&lamps, Vec3::Z * 3.0, &eye.volume(), 0.0, stirred);
            shadows.fresh.len()
        };
        assert_eq!(
            [update(Some(&[])), update(Some(&[])), update(Some(&[]))],
            [4, 1, 0]
        );
        assert_eq!(update(Some(&[[0.0, -2.0, 0.0, 0.1]])), 1);
        assert_eq!(update(Some(&[[0.0, -20.0, 0.0, 0.1]])), 0);
        assert_eq!(update(None), 4);
        assert!(shadows.data(&lamps, 0)[0] > 0.0);
        assert_eq!(shadows.data(&lamps, 1)[..2], [0.0; 2]);
    }
}
