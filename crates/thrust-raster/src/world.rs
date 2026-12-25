use crate::actors::{matrix_rows, stretch};
use crate::backend::{Backend, Filter, Pixels, TextureLayout};
use crate::cascades::Volume;
use crate::meshes::Shape;
use crate::motion::{hash, moves, posed, rooted};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::{Affine3A, Vec2, Vec3, Vec3A, Vec4};
use thrust_core::{Error, Result};
use thrust_scene::{Environment, Instance, Motion, Visibility};

const COLUMNS: usize = 512;
const FEW_CHANGES: usize = 64;
const SEEN: u8 = 1;
const CASTS: u8 = 2;
const RAINY: u8 = 4;
const SWAYS: u8 = 8;
const CHOOSES: u8 = 16;
const SKINNED: u8 = 32;
const OWN: u8 = 6;
const DRIFTS: f32 = 2.0;
const MOST_STIRRED: usize = 256;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Record {
    rows: [[f32; 4]; 3],
    motion: [f32; 4],
}

struct Figure {
    instance: u32,
    center: Vec3,
    radius: f32,
}

struct Mover {
    instance: u32,
    base: Affine3A,
    motion: Motion,
}

pub(crate) struct Moment<'a> {
    pub eye: Vec3,
    pub time: f32,
    pub pixels: f32,
    pub environment: &'a Environment,
    pub anchor: Vec2,
}

pub(crate) struct World<B: Backend> {
    records: Vec<Record>,
    spheres: Vec<[f32; 4]>,
    meshes: Vec<u32>,
    states: Vec<u8>,
    count: usize,
    movers: Vec<Mover>,
    figures: Vec<Figure>,
    map: B::Texture,
    changed: Vec<u32>,
    masks: Vec<u16>,
    starts: Vec<u32>,
    counts: Vec<u32>,
    mesh_count: usize,
    veils: bool,
    floats: Vec<u32>,
    stirred: Vec<[f32; 4]>,
    pub visible: Vec<u32>,
}

fn first_state(visibility: Visibility, motion: Motion, veils: bool) -> u8 {
    let own = match (visibility, motion) {
        (Visibility::Veil, Motion::Drift { .. }) => 0,
        (Visibility::Veil, _) if veils => SEEN,
        (_, Motion::Blanket { .. } | Motion::Litter { .. })
        | (Visibility::Interior | Visibility::Veil, _) => 0,
        (Visibility::Solid, _) => SEEN | CASTS,
        (Visibility::Shadowless | Visibility::Glass, _) => SEEN,
        (Visibility::RainOnly, _) => return SEEN | SEEN << OWN | RAINY,
    };
    own | own << OWN
}

fn shown(state: u8, on: bool) -> u8 {
    let hidden = state & !(SEEN | CASTS);
    if on {
        hidden | state >> OWN & (SEEN | CASTS)
    } else {
        hidden
    }
}

fn chosen(record: &Record, eye: Vec3, anchor: Vec2) -> bool {
    let eye = eye + Vec3::new(anchor.x, 0.0, anchor.y);
    let [size, range, packed, _] = record.motion;
    let (finest, coarsest) = (packed as u32 & 1 != 0, packed as u32 & 2 != 0);
    let gap = |x: f32, z: f32, size: f32| {
        let x = ((eye.x - x).abs() - size * 0.5).max(0.0);
        let z = ((eye.z - z).abs() - size * 0.5).max(0.0);
        x.hypot(z)
    };
    let (x, z) = (record.rows[0][3] + anchor.x, record.rows[2][3] + anchor.y);
    let wide = size * 2.0;
    let refined = !finest && gap(x, z, size) < range * size;
    let center = |value: f32| ((value / wide).floor() + 0.5) * wide;
    let reached = coarsest || gap(center(x), center(z), wide) < range * wide;
    reached && !refined
}

impl<B: Backend> World<B> {
    pub fn new(device: &B, limit: usize, meshes: usize, views: usize, veils: bool) -> Result<Self> {
        let rows = limit.div_ceil(COLUMNS).max(1);
        if rows as u32 > device.limits().largest_texture {
            return Err(Error::new("raster.limit", "too many instances"));
        }
        let size = [COLUMNS as u32 * 4, rows as u32];
        let layout = TextureLayout::plain(Pixels::Rows, size, Filter::Exact, None);
        let limit = rows * COLUMNS;
        Ok(Self {
            records: vec![Record::zeroed(); limit],
            spheres: vec![[0.0; 4]; limit],
            meshes: vec![0; limit],
            states: vec![0; limit],
            count: 0,
            movers: Vec::with_capacity(limit.min(1024)),
            figures: Vec::new(),
            map: device.texture(layout)?,
            changed: Vec::with_capacity(limit * 2),
            masks: vec![0; limit],
            starts: vec![0; meshes * views + 1],
            counts: vec![0; meshes * views],
            mesh_count: meshes,
            veils,
            floats: Vec::new(),
            stirred: Vec::with_capacity(MOST_STIRRED),
            visible: Vec::with_capacity(limit * views),
        })
    }

    pub fn map(&self) -> &B::Texture {
        &self.map
    }

    pub fn set(&mut self, index: usize, instance: &Instance, shape: &Shape, skin: Option<[f32; 4]>) {
        let mut state = first_state(instance.visibility, instance.motion, self.veils);
        let floats = self.veils
            && instance.visibility == Visibility::Veil
            && matches!(instance.motion, Motion::Drift { .. });
        let (kind, motion) = instance.motion.record();
        let motion = match (skin, instance.motion) {
            (Some(skin), _) => {
                state |= SKINNED;
                skin
            }
            (_, Motion::Detail { .. }) => {
                state |= CHOOSES;
                [motion[0], motion[1], motion[2] + motion[3] * 2.0, 0.0]
            }
            (
                _,
                Motion::Drift {
                    phase,
                    life,
                    turn,
                    wander,
                },
            ) if floats => [phase, life, turn, DRIFTS + wander],
            _ if kind == 1 => {
                state |= SWAYS;
                let shed = if motion[3] > 0.0 { -1.0 } else { motion[1] };
                [motion[0], shed, motion[2], 1.0]
            }
            _ => [0.0; 4],
        };
        self.forget_motion(index);
        if floats {
            self.floats.push(index as u32);
        }
        if moves(instance.motion) && !floats {
            self.movers.push(Mover {
                instance: index as u32,
                base: instance.transform,
                motion: instance.motion,
            });
        }
        self.meshes[index] = instance.mesh as u32;
        self.states[index] = state;
        self.records[index].motion = motion;
        self.count = self.count.max(index + 1);
        if skin.is_some() {
            self.remember(index, shape.center, shape.radius);
        }
        self.transform(index, &instance.transform, shape.center, shape.radius);
    }

    fn figure(&self, index: usize) -> std::result::Result<usize, usize> {
        self.figures
            .binary_search_by_key(&(index as u32), |figure| figure.instance)
    }

    fn remember(&mut self, index: usize, center: Vec3, radius: f32) {
        let figure = Figure {
            instance: index as u32,
            center,
            radius,
        };
        match self.figure(index) {
            Ok(place) => self.figures[place] = figure,
            Err(place) => self.figures.insert(place, figure),
        }
    }

    fn transform(&mut self, index: usize, matrix: &Affine3A, center: Vec3, radius: f32) {
        let (mut center, mut radius) = (center, radius);
        if self.states[index] & SKINNED != 0
            && let Ok(place) = self.figure(index)
        {
            (center, radius) = (self.figures[place].center, self.figures[place].radius);
        }
        self.records[index].rows = matrix_rows(matrix);
        self.changed.push(index as u32);
        self.bound(index, matrix, center, radius);
        if self.changed.len() == self.changed.capacity() {
            self.changed.sort_unstable();
            self.changed.dedup();
        }
    }

    fn bound(&mut self, index: usize, matrix: &Affine3A, center: Vec3, radius: f32) {
        let [x, y, z] = matrix.transform_point3(center).to_array();
        let sway = if self.states[index] & SWAYS != 0 { 1.6 } else { 1.0 };
        self.stir(index);
        self.spheres[index] = [x, y, z, radius * stretch(matrix) * sway];
        self.stir(index);
    }

    fn stir(&mut self, index: usize) {
        if self.states[index] & CASTS != 0 && self.stirred.len() < MOST_STIRRED {
            self.stirred.push(self.spheres[index]);
        }
    }

    pub fn stir_mesh(&mut self, mesh: usize) {
        for index in 0..self.count {
            if self.meshes[index] == mesh as u32 {
                self.stir(index);
            }
        }
    }

    pub fn stirred(&self) -> Option<&[[f32; 4]]> {
        (self.stirred.len() < MOST_STIRRED).then_some(&self.stirred)
    }

    pub fn settle(&mut self) {
        self.stirred.clear();
    }

    pub fn is_shown(&self, index: usize) -> bool {
        self.states[index] & SEEN != 0
    }

    pub fn matrix(&self, index: usize) -> Affine3A {
        let [x, y, z] = self.records[index].rows;
        Affine3A::from_cols(
            Vec3A::new(x[0], y[0], z[0]),
            Vec3A::new(x[1], y[1], z[1]),
            Vec3A::new(x[2], y[2], z[2]),
            Vec3A::new(x[3], y[3], z[3]),
        )
    }

    pub fn shift(&mut self, way: Vec3) {
        for record in &mut self.records[..self.count] {
            for (row, way) in record.rows.iter_mut().zip(way.to_array()) {
                row[3] -= way;
            }
        }
        for sphere in self.spheres[..self.count].iter_mut().chain(&mut self.stirred) {
            *sphere = (Vec4::from_array(*sphere) - way.extend(0.0)).to_array();
        }
        for mover in &mut self.movers {
            mover.base.translation -= Vec3A::from(way);
        }
        self.changed.clear();
        self.changed.extend(0..self.count as u32);
    }

    pub fn guide(&mut self, index: usize, transform: Option<Affine3A>, shape: &Shape) {
        let now = shown(self.states[index], transform.is_some());
        if now != self.states[index] {
            self.stir(index);
            self.states[index] = now;
            self.stir(index);
        }
        if let Some(matrix) = transform.filter(|matrix| matrix_rows(matrix) != self.records[index].rows) {
            self.transform(index, &matrix, shape.center, shape.radius);
        }
    }

    pub fn reshape(&mut self, index: usize, center: Vec3, radius: f32) {
        self.remember(index, center, radius);
        let matrix = self.matrix(index);
        self.bound(index, &matrix, center, radius);
    }

    pub fn remove(&mut self, index: usize) -> usize {
        self.stir(index);
        self.states[index] = 0;
        self.forget_motion(index);
        self.meshes[index] as usize
    }

    fn forget_motion(&mut self, index: usize) {
        if index >= self.count {
            return;
        }
        self.movers.retain(|mover| mover.instance != index as u32);
        self.floats.retain(|other| *other != index as u32);
    }

    pub fn mesh_of(&self, index: usize) -> usize {
        self.meshes[index] as usize
    }

    pub fn animate(&mut self, shapes: &[Shape], moment: &Moment) {
        for number in 0..self.movers.len() {
            let mover = &self.movers[number];
            let index = mover.instance as usize;
            let matrix = posed(
                &mover.base,
                mover.motion,
                moment.time,
                moment.environment.wind,
                moment.anchor,
            );
            let shape = shapes[self.meshes[index] as usize];
            self.transform(index, &matrix, shape.center, shape.radius);
        }
    }

    pub fn flush(&mut self, device: &B) -> Result<()> {
        if self.changed.is_empty() {
            return Ok(());
        }
        if self.changed.len() <= FEW_CHANGES {
            for index in &self.changed {
                let index = *index as usize;
                let place = [index % COLUMNS * 4, index / COLUMNS, 4, 1];
                device.write_texture(&self.map, 0, place, bytemuck::bytes_of(&self.records[index]))?;
            }
        } else {
            let row = |index: Option<&u32>| index.copied().unwrap_or(0) as usize / COLUMNS;
            let (first, last) = (row(self.changed.iter().min()), row(self.changed.iter().max()));
            let bytes = bytemuck::cast_slice(&self.records[first * COLUMNS..(last + 1) * COLUMNS]);
            let place = [0, first, COLUMNS * 4, last + 1 - first];
            device.write_texture(&self.map, 0, place, bytes)?;
        }
        self.changed.clear();
        Ok(())
    }

    fn hidden(&self, index: usize, state: u8, moment: &Moment) -> bool {
        let record = &self.records[index];
        if state & CHOOSES != 0 {
            return !chosen(record, moment.eye, moment.anchor);
        }
        if state & RAINY != 0 {
            return moment.environment.rain <= 0.05;
        }
        let snow = moment.environment.snow;
        if snow <= 0.0 {
            return false;
        }
        let root = rooted(record.rows[0][3], record.rows[2][3], moment.anchor);
        let bare = 0.2 + 0.5 * hash(root.x, root.y);
        snow * record.motion[2] > 0.9 || record.motion[1] < 0.0 && snow > bare
    }

    pub fn cull(&mut self, views: &[Volume], moment: &Moment) {
        self.counts.fill(0);
        for index in 0..self.count {
            let state = self.states[index];
            if state & SEEN == 0 {
                self.masks[index] = 0;
                continue;
            }
            let mut mask = 0;
            let special = state & (CHOOSES | RAINY | SWAYS) != 0;
            if !(special && self.hidden(index, state, moment)) {
                let [x, y, z, radius] = self.spheres[index];
                let center = Vec3::new(x, y, z);
                let mesh = self.meshes[index] as usize;
                let reach = radius * moment.pixels;
                let near = reach * reach >= center.distance_squared(moment.eye);
                let casts = state & CASTS != 0;
                for (view, volume) in views.iter().enumerate() {
                    let large = if volume.shadow {
                        casts & (radius >= volume.smallest)
                    } else {
                        near
                    };
                    let shown = large & volume.touches(center, radius);
                    mask |= u16::from(shown) << view;
                    self.counts[view * self.mesh_count + mesh] += u32::from(shown);
                }
            }
            self.masks[index] = mask;
        }
        for index in &self.floats {
            self.counts[self.meshes[*index as usize] as usize] += 1;
        }
        let mut sum = 0;
        for (start, count) in self.starts.iter_mut().zip(&mut self.counts) {
            *start = sum;
            sum += *count;
            *count = 0;
        }
        self.starts[self.mesh_count * views.len()..].fill(sum);
        self.visible.resize(sum as usize, 0);
        for index in 0..self.count {
            let mut mask = self.masks[index];
            while mask != 0 {
                let view = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let slot = view * self.mesh_count + self.meshes[index] as usize;
                self.visible[(self.starts[slot] + self.counts[slot]) as usize] = index as u32;
                self.counts[slot] += 1;
            }
        }
        for index in &self.floats {
            let slot = self.meshes[*index as usize] as usize;
            self.visible[(self.starts[slot] + self.counts[slot]) as usize] = *index;
            self.counts[slot] += 1;
        }
    }

    pub fn group(&self, view: usize, mesh: usize) -> [u32; 2] {
        let slot = view * self.mesh_count + mesh;
        [self.starts[slot], self.counts[slot]]
    }

    pub fn seen(&self, view: usize) -> u32 {
        self.counts[view * self.mesh_count..][..self.mesh_count]
            .iter()
            .sum()
    }

    pub fn delete(self, device: &B) {
        device.delete_texture(self.map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(x: f32, z: f32, size: f32, packed: f32) -> Record {
        let mut record = Record::zeroed();
        (record.rows[0][3], record.rows[2][3]) = (x, z);
        record.motion = [size, 1.5, packed, 0.0];
        record
    }

    #[test]
    fn one_level_of_detail_covers_each_place() {
        let levels = [(8.0, 1.0), (16.0, 0.0), (32.0, 2.0)];
        for step in 0..200 {
            let eye = Vec3::new(step as f32 * 0.7 - 60.0, 2.0, step as f32 * 0.3);
            let (x, z) = ((step * 37 % 128) as f32 + 0.5, (step * 53 % 128) as f32 + 0.5);
            let shown = levels.iter().filter(|(size, packed)| {
                let center = |value: f32| ((value / size).floor() + 0.5) * size;
                chosen(&tile(center(x), center(z), *size, *packed), eye, Vec2::ZERO)
            });
            assert_eq!(shown.count(), 1, "{x} {z} from {eye}");
        }
    }

    #[test]
    fn guiding_keeps_what_an_instance_may_show() {
        for (visibility, bits) in [
            (Visibility::Solid, SEEN | CASTS),
            (Visibility::Shadowless, SEEN),
            (Visibility::RainOnly, SEEN),
            (Visibility::Interior, 0),
            (Visibility::Veil, SEEN),
        ] {
            let state = first_state(visibility, Motion::Guided, true);
            assert_eq!(state & (SEEN | CASTS), bits, "{visibility:?}");
            let hidden = shown(state, false);
            assert_eq!(hidden & (SEEN | CASTS), 0, "{visibility:?}");
            assert_eq!(shown(hidden, true), state, "{visibility:?}");
        }
        assert_eq!(
            first_state(Visibility::Solid, Motion::Blanket { depth: 0.1 }, false),
            0
        );
    }
}
