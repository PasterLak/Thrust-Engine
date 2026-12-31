use crate::cascades::Eye;
use crate::floors::{Bounds, UNIT, seen};
use thrust_core::math::{Affine3A, Mat4, Vec3, Vec3A};
use thrust_core::{Error, Result, Slots};
use thrust_scene::Decal;

const MOST_RECEIVERS: usize = 16;

pub(crate) struct Painted {
    decal: Decal,
    inverse: Affine3A,
    bounds: Bounds,
    receivers: Vec<u32>,
}

pub(crate) struct Decals {
    entries: Vec<Option<Painted>>,
    slots: Slots,
    pub order: Vec<u32>,
}

pub struct Paint {
    pub rows: [[f32; 4]; 3],
    pub opacity: f32,
    pub material: u32,
    pub window: [i32; 4],
}

pub fn overlap(one: [i32; 4], other: [i32; 4]) -> [i32; 4] {
    let start = [0, 1].map(|axis| one[axis].max(other[axis]));
    let end = [0, 1].map(|axis| (one[axis] + one[axis + 2]).min(other[axis] + other[axis + 2]));
    let [width, height] = [0, 1].map(|axis| (end[axis] - start[axis]).max(0));
    [start[0], start[1], width, height]
}

fn unknown() -> Error {
    Error::new("render.unknown", "unknown decal")
}

pub(crate) fn window(eye: &Eye, matrix: Mat4, bounds: &Bounds, size: [u32; 2]) -> Option<[i32; 4]> {
    let [width, height] = size.map(|side| side as f32);
    if !seen(&eye.volume(), bounds) {
        return None;
    }
    let (mut low, mut high) = ([1.0f32; 2], [-1.0f32; 2]);
    for corner in bounds.corners() {
        let clip = matrix * corner.extend(1.0);
        if clip.w < 0.05 {
            return Some([0, 0, size[0] as i32, size[1] as i32]);
        }
        for (axis, value) in [clip.x / clip.w, clip.y / clip.w].into_iter().enumerate() {
            low[axis] = low[axis].min(value);
            high[axis] = high[axis].max(value);
        }
    }
    let pixel = |value: f32, side: f32| (value.clamp(-1.0, 1.0) * 0.5 + 0.5) * side;
    let start = [pixel(low[0], width).floor(), pixel(low[1], height).floor()];
    let end = [pixel(high[0], width).ceil(), pixel(high[1], height).ceil()];
    let [x, y] = start.map(|value| value as i32);
    let (across, along) = (end[0] as i32 - x, end[1] as i32 - y);
    (across > 0 && along > 0).then_some([x, y, across, along])
}

impl Decals {
    pub fn new(first: &[Decal], room: usize, receivers: impl Fn(&Bounds, &Affine3A, &mut Vec<u32>)) -> Self {
        let mut output = Self {
            entries: (0..first.len() + room).map(|_| None).collect(),
            slots: Slots::new(first.len(), room),
            order: Vec::with_capacity(first.len() + room),
        };
        for (index, decal) in first.iter().enumerate() {
            output.put(index, decal, &receivers);
        }
        output
    }

    fn put(&mut self, index: usize, decal: &Decal, receivers: impl Fn(&Bounds, &Affine3A, &mut Vec<u32>)) {
        let mut found = match self.entries[index].take() {
            Some(old) => old.receivers,
            None => Vec::with_capacity(MOST_RECEIVERS),
        };
        found.clear();
        let bounds = UNIT.moved(&decal.transform);
        receivers(&bounds, &decal.transform, &mut found);
        found.truncate(MOST_RECEIVERS);
        self.entries[index] = Some(Painted {
            decal: *decal,
            inverse: decal.transform.inverse(),
            bounds,
            receivers: found,
        });
        self.order.retain(|other| *other != index as u32);
        self.order.push(index as u32);
    }

    pub fn add(
        &mut self,
        decal: &Decal,
        receivers: impl Fn(&Bounds, &Affine3A, &mut Vec<u32>),
    ) -> Result<usize> {
        let taken = self.slots.take();
        let (slot, id) = taken.ok_or_else(|| Error::new("render.room", "no room for another decal"))?;
        let index = self.slots.first() + slot;
        self.put(index, decal, receivers);
        Ok(id)
    }

    fn find(&self, id: usize) -> Result<usize> {
        let index = self.slots.place(id).ok_or_else(unknown)?;
        self.entries
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(unknown)?;
        Ok(index)
    }

    pub fn shift(&mut self, way: Vec3) {
        for entry in self.entries.iter_mut().flatten() {
            entry.decal.transform.translation -= Vec3A::from(way);
            entry.inverse = entry.decal.transform.inverse();
            entry.bounds.shift(way);
        }
    }

    pub fn fade(&mut self, id: usize, opacity: f32) -> Result<()> {
        let index = self.find(id)?;
        if let Some(entry) = &mut self.entries[index] {
            entry.decal.opacity = opacity;
        }
        Ok(())
    }

    pub fn remove(&mut self, id: usize) -> Result<()> {
        let index = self.find(id)?;
        self.entries[index] = None;
        self.order.retain(|other| *other != index as u32);
        self.slots.release(index);
        Ok(())
    }

    pub fn shown<'a>(
        &'a self,
        eye: &'a Eye,
        matrix: Mat4,
        size: [u32; 2],
    ) -> impl Iterator<Item = (Paint, &'a [u32])> {
        self.order.iter().filter_map(move |index| {
            let entry = self.entries[*index as usize].as_ref()?;
            if entry.decal.opacity <= 0.0 || entry.receivers.is_empty() {
                return None;
            }
            let window = window(eye, matrix, &entry.bounds, size)?;
            let paint = Paint {
                rows: crate::actors::matrix_rows(&entry.inverse),
                opacity: entry.decal.opacity.min(1.0),
                material: entry.decal.material.0 as u32,
                window,
            };
            Some((paint, entry.receivers.as_slice()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FAR, NEAR};
    use thrust_core::math::Vec3;
    use thrust_scene::MaterialId;

    #[test]
    fn a_decal_is_drawn_only_where_it_can_be_seen() {
        let eye = Eye::face(Vec3::ZERO, 5, 1.0);
        let matrix = eye.matrix(NEAR, FAR);
        let place = |x: f32, z: f32| UNIT.moved(&Affine3A::from_translation(Vec3::new(x, 0.0, z)));
        let look = |bounds: &Bounds| window(&eye, matrix, bounds, [100, 100]);
        let [x, y, width, height] = look(&place(0.0, -10.5)).expect("ahead");
        assert_eq!((x, y), (47, 47));
        assert_eq!((width, height), (6, 6));
        assert_eq!(look(&place(0.0, 5.0)), None);
        assert_eq!(look(&place(0.0, 0.0)), Some([0, 0, 100, 100]));
    }

    #[test]
    fn removed_decals_make_room() {
        let decal = Decal {
            transform: Affine3A::IDENTITY,
            material: MaterialId(0),
            opacity: 1.0,
        };
        let none = |_: &Bounds, _: &Affine3A, found: &mut Vec<u32>| found.push(7);
        let mut decals = Decals::new(&[decal], 1, none);
        let id = decals.add(&decal, none).expect("room");
        assert!(decals.add(&decal, none).is_err());
        decals.fade(id, 0.5).expect("known");
        decals.remove(id).expect("known");
        assert!(decals.remove(id).is_err());
        assert_eq!(decals.order, [0]);
        assert!(decals.add(&decal, none).is_ok());
    }
}
