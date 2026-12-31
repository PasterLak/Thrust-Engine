use crate::live::{limit, unknown};
use crate::scene::{Lamp, Material, MaterialFlags, Motion, SceneDesc, SceneMesh};
use crate::tree::{Bounds, LampNode, LampPull, Source, Tree};
use thrust_asset::{Mesh, PROFILE_COLUMNS, PROFILE_ROWS, encode_normal};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result, Slots};
use thrust_gpu::{BufferId, Commands, Gpu};

const NIGHT: u32 = 1;
const SPOT: u32 = 2;
const AREA: u32 = 4;
const SHINING: u32 = 8;
const NOTHING: u32 = u32::MAX;
const CLEARANCE: f32 = 0.35;
const BULB: f32 = 0.08;
const FAINT: f32 = 0.004;
pub(crate) const MAX_LAMPS: usize = 4096;

impl LampRecord {
    fn source(&self) -> Source {
        let color = Vec3::from(self.color);
        let bright = color.dot(vec3(0.2126, 0.7152, 0.0722)).max(0.0);
        let (power, extent) = match self.flags & (SHINING | AREA) {
            0 => (bright, 0.0),
            AREA => (bright, self.shape[0].hypot(self.shape[1])),
            _ => (
                bright * self.shape[1] * 0.25 / std::f32::consts::PI,
                self.shape[0],
            ),
        };
        Source {
            center: self.position.into(),
            power,
            extent,
        }
    }
}

trait Shining {
    fn record(&self) -> LampRecord;
    fn bounds(&self) -> Option<Bounds>;
}

#[derive(Clone, Copy, Pod, Zeroable, PartialEq, Debug)]
#[repr(C)]
pub(crate) struct LampRecord {
    pub(crate) position: [f32; 3],
    radius: f32,
    color: [f32; 3],
    flags: u32,
    clearance: f32,
    bulb: f32,
    axis: u32,
    up: u32,
    shape: [f32; 2],
    cookie: u32,
    profile: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct EmitterRecord {
    shares: u64,
    geometry: u32,
    instance: u32,
    count: u32,
    area: f32,
    padding: [u32; 2],
}

struct Emitter {
    instance: usize,
    material: usize,
    center: Vec3,
    reach: f32,
    area: f32,
    hidden: bool,
}

pub(crate) struct Lamps {
    pub(crate) records: Vec<LampRecord>,
    pub(crate) bounds: Vec<Option<Bounds>>,
    tree: Tree,
    slots: Slots,
    pub first_lamp: usize,
    first_emitter: usize,
    emitters: Vec<Emitter>,
    pub lights: BufferId,
    pub nodes: BufferId,
    pub pulls: BufferId,
    weights: Vec<LampPull>,
    pub profiles: BufferId,
    pub shining: BufferId,
    bright_meshes: Vec<bool>,
    daylight: usize,
    pub(crate) glows: usize,
    changed: bool,
    pub(crate) moved: bool,
}

fn axes(direction: Vec3, up: Vec3) -> [Vec3; 2] {
    let direction = direction.normalize_or(-Vec3::Y);
    let side = direction.cross(up);
    let side = if side.length_squared() > 1e-8 {
        side.normalize()
    } else {
        direction.any_orthonormal_vector()
    };
    [direction, side.cross(direction)]
}

impl Shining for Lamp {
    fn record(&self) -> LampRecord {
        let night = if self.night_only { NIGHT } else { 0 };
        let mut record = LampRecord {
            position: self.position.to_array(),
            radius: self.radius.max(1e-3),
            color: self.color.to_array(),
            flags: night,
            clearance: self.clearance,
            bulb: self.bulb,
            cookie: NOTHING,
            profile: self.profile.map_or(NOTHING, |profile| profile as u32),
            ..LampRecord::zeroed()
        };
        let [mut axis, mut up] = axes(-Vec3::Y, Vec3::Z);
        if let Some(panel) = &self.panel {
            [axis, up] = axes(panel.direction, panel.up);
            record.flags |= AREA;
            record.shape = panel.size.map(|size| size.max(1e-3) * 0.5);
        } else if let Some(spot) = &self.spot {
            [axis, up] = axes(spot.direction, spot.up);
            record.flags |= SPOT;
            let edge = spot.outer.clamp(0.01, 3.1).cos();
            record.shape = [edge, 1.0 / (spot.inner.clamp(0.0, 3.0).cos() - edge).max(1e-3)];
            record.cookie = spot.cookie.map_or(NOTHING, |material| material as u32);
        }
        record.axis = encode_normal(axis.to_array());
        record.up = encode_normal(up.to_array());
        record
    }

    fn bounds(&self) -> Option<Bounds> {
        if self.color.max_element() <= 0.0 {
            return None;
        }
        Some(match (&self.panel, &self.spot) {
            (Some(panel), _) => Bounds::ball(self.position, self.radius + panel.size[0].hypot(panel.size[1])),
            (None, Some(spot)) => Bounds::cone(
                self.position,
                self.radius,
                axes(spot.direction, spot.up)[0],
                spot.outer,
            ),
            (None, None) => Bounds::ball(self.position, self.radius),
        })
    }
}

fn shine(material: &Material) -> Vec3 {
    Vec3::from(material.color) * material.emissive
}

fn shares(mesh: &Mesh) -> (Vec<f32>, f32) {
    let place = |index: &u32| Vec3::from(mesh.vertices[*index as usize].position);
    let mut sum = 0.0;
    let sums: Vec<f32> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|corner| {
            let [a, b, c] = [place(&corner[0]), place(&corner[1]), place(&corner[2])];
            sum += (b - a).cross(c - a).length() * 0.5;
            sum
        })
        .collect();
    (sums.iter().map(|part| part / sum.max(1e-12)).collect(), sum)
}

fn shining_parts<'a>(
    mesh: &'a SceneMesh,
    materials: &'a [Material],
) -> impl Iterator<Item = (usize, usize, &'a Mesh)> {
    let parts = mesh.parts.iter().enumerate();
    parts
        .filter(|(_, (material, _))| materials[material.0].flags.contains(MaterialFlags::LIGHT))
        .map(|(index, (material, part))| (index, material.0, part))
}

impl Lamps {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc, first_geometry: impl Fn(usize) -> u32) -> Result<Self> {
        let old = desc.lights.iter().map(|light| Lamp {
            position: light.position.into(),
            radius: light.radius,
            color: light.color.into(),
            clearance: CLEARANCE,
            bulb: BULB,
            night_only: true,
            ..Lamp::default()
        });
        let all: Vec<_> = old.chain(desc.lamps.iter().copied()).collect();
        if let Some(profile) = all.iter().filter_map(|lamp| lamp.profile).max()
            && profile >= desc.profiles.len()
        {
            return Err(unknown("light profile"));
        }
        let mut records: Vec<_> = all.iter().map(Lamp::record).collect();
        let mut bounds: Vec<_> = all.iter().map(Lamp::bounds).collect();
        let (first_lamp, first_emitter) = (desc.lights.len(), records.len());

        let mut tables: Vec<f32> = Vec::new();
        let mut starts = std::collections::HashMap::new();
        for (index, mesh) in desc.meshes.iter().enumerate() {
            for (part, _, geometry) in shining_parts(mesh, &desc.materials) {
                let (sums, area) = shares(geometry);
                starts.insert((index, part), (tables.len(), sums.len(), area));
                tables.extend(sums);
            }
        }
        if tables.is_empty() {
            tables.push(1.0);
        }
        let table = gpu.create_buffer_with(bytemuck::cast_slice(&tables))?;
        let mut emitters = Vec::new();
        let mut sources = Vec::new();
        for (instance, placed) in desc.instances.iter().enumerate() {
            let mesh = &desc.meshes[placed.mesh.0];
            for (part, material, geometry) in shining_parts(mesh, &desc.materials) {
                if !matches!(placed.motion, Motion::Still | Motion::Guided) {
                    return Err(Error::new(
                        "render.light_mesh",
                        "a mesh that lights the scene must be still or guided",
                    ));
                }
                let (start, count, area) = starts[&(placed.mesh.0, part)];
                let (center, reach) = thrust_asset::bounding_sphere(geometry.vertices.iter());
                sources.push(EmitterRecord {
                    shares: gpu.address(table)? + start as u64 * 4,
                    geometry: first_geometry(instance) + part as u32,
                    instance: instance as u32,
                    count: count as u32,
                    area,
                    padding: [0; 2],
                });
                let emitter = Emitter {
                    instance,
                    material,
                    center,
                    reach,
                    area,
                    hidden: false,
                };
                let (record, bound) = emitter.record(
                    emitters.len(),
                    shine(&desc.materials[material]),
                    &placed.transform,
                );
                records.push(record);
                bounds.push(bound);
                emitters.push(emitter);
            }
        }
        if sources.is_empty() {
            sources.push(EmitterRecord::zeroed());
        }
        let first_live = records.len();
        let capacity = first_live + desc.room.lamps + desc.particle_extras.lamps;
        if capacity > MAX_LAMPS {
            return Err(limit(&format!("more than {MAX_LAMPS} lamps and lighting meshes")));
        }
        records.resize(capacity, LampRecord::zeroed());
        bounds.resize(capacity, None);
        let mut profiles: Vec<f32> = Vec::with_capacity(desc.profiles.len() * PROFILE_COLUMNS * PROFILE_ROWS);
        for profile in &desc.profiles {
            if profile.strengths.len() != PROFILE_COLUMNS * PROFILE_ROWS {
                return Err(Error::new(
                    "render.light_profile",
                    "a light profile has the wrong size",
                ));
            }
            profiles.extend(&profile.strengths);
        }
        if profiles.is_empty() {
            profiles.push(1.0);
        }
        let blank = |count: usize, size: usize| vec![0u8; count.max(1) * size];
        let mut lamps = Self {
            lights: gpu.create_buffer_with(&blank(capacity, size_of::<LampRecord>()))?,
            nodes: gpu.create_buffer_with(&blank(capacity * 2, size_of::<LampNode>()))?,
            pulls: gpu.create_buffer_with(&blank(capacity * 2, size_of::<LampPull>()))?,
            weights: Vec::with_capacity(capacity * 2),
            profiles: gpu.create_buffer_with(bytemuck::cast_slice(&profiles))?,
            shining: gpu.create_buffer_with(bytemuck::cast_slice(&sources))?,
            slots: Slots::new(first_live - first_lamp, desc.room.lamps),
            tree: Tree::new(capacity),
            bright_meshes: desc
                .meshes
                .iter()
                .map(|mesh| shining_parts(mesh, &desc.materials).next().is_some())
                .collect(),
            daylight: 0,
            glows: 0,
            first_lamp,
            first_emitter,
            emitters,
            records,
            bounds,
            changed: true,
            moved: true,
        };
        lamps.prepare();
        Ok(lamps)
    }

    pub fn brightens(&self, mesh: usize) -> bool {
        self.bright_meshes.get(mesh).copied().unwrap_or(false)
    }

    pub fn count(&self) -> u32 {
        self.records.len() as u32
    }

    pub fn steady(&self) -> u32 {
        self.daylight as u32
    }

    pub fn active_nodes(&self, night: f32) -> u32 {
        if night > 0.0 || self.daylight + self.glows > 0 {
            self.tree.nodes().len() as u32
        } else {
            0
        }
    }

    fn write(&mut self, index: usize, record: LampRecord, bounds: Option<Bounds>) {
        self.changed |= self.records[index] != record;
        self.moved |= self.bounds[index] != bounds;
        self.records[index] = record;
        self.bounds[index] = bounds;
    }

    fn place(&self, id: usize) -> Option<usize> {
        if id < self.first_emitter - self.first_lamp {
            return Some(self.first_lamp + id);
        }
        self.slots
            .find(id)
            .map(|slot| self.first_lamp + self.slots.first() + slot)
    }

    pub fn set(&mut self, id: usize, lamp: &Lamp) -> Result<()> {
        let index = self.place(id).ok_or_else(|| unknown("lamp"))?;
        self.write(index, lamp.record(), lamp.bounds());
        Ok(())
    }

    pub fn add(&mut self, lamp: &Lamp) -> Result<usize> {
        let (_, id) = self.slots.take().ok_or_else(|| limit("more lamps"))?;
        self.set(id, lamp)?;
        Ok(id)
    }

    pub fn remove(&mut self, id: usize) -> Result<()> {
        let slot = self.slots.find(id).ok_or_else(|| unknown("lamp"))?;
        let index = self.first_lamp + self.slots.first() + slot;
        self.write(index, LampRecord::zeroed(), None);
        self.slots.give(slot);
        Ok(())
    }

    pub fn follow(&mut self, instance: usize, transform: Option<&Affine3A>) {
        for index in 0..self.emitters.len() {
            if self.emitters[index].instance != instance {
                continue;
            }
            self.emitters[index].hidden = transform.is_none();
            let emitter = &self.emitters[index];
            let place = self.first_emitter + index;
            match transform {
                Some(transform) => {
                    let color = self.records[place].color.into();
                    let (record, bounds) = emitter.record(index, color, transform);
                    self.write(place, record, bounds);
                }
                None => {
                    let mut record = self.records[place];
                    record.radius = 1e-3;
                    self.write(place, record, None);
                }
            }
        }
    }

    pub fn recolor(&mut self, material: usize, look: &Material) {
        for index in 0..self.emitters.len() {
            if self.emitters[index].material != material {
                continue;
            }
            let place = self.first_emitter + index;
            let (record, bounds) = recolored(self.records[place], shine(look), self.emitters[index].hidden);
            self.write(place, record, bounds);
        }
    }

    pub fn forget(&mut self, instance: usize) {
        self.follow(instance, None);
        for emitter in &mut self.emitters {
            if emitter.instance == instance {
                (emitter.instance, emitter.material) = (usize::MAX, usize::MAX);
            }
        }
    }

    pub fn prepare(&mut self) {
        if !std::mem::take(&mut self.moved) {
            return;
        }
        self.changed = true;
        self.tree.build(&self.bounds);
        let lit = self.records.iter().zip(&self.bounds);
        self.daylight = lit
            .filter(|(record, bounds)| bounds.is_some() && record.radius > 0.0 && record.flags & NIGHT == 0)
            .count();
    }

    pub fn upload(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if std::mem::take(&mut self.changed) && !self.records.is_empty() {
            commands.write_buffer(self.lights, bytemuck::cast_slice(&self.records))?;
            let records = &self.records;
            self.tree.weigh(&mut self.weights, |lamp| records[lamp].source());
            commands.write_buffer(self.pulls, bytemuck::cast_slice(&self.weights))?;
            commands.update_buffer(self.nodes, bytemuck::cast_slice(self.tree.nodes()))?;
        }
        Ok(())
    }
}

fn glow(color: Vec3, center: Vec3, [reach, area]: [f32; 2]) -> (f32, Option<Bounds>) {
    let power = color.max_element() * area;
    let radius = (power / FAINT).sqrt().max(reach * 2.0);
    (radius, (power > 0.0).then(|| Bounds::ball(center, radius)))
}

fn recolored(mut record: LampRecord, color: Vec3, hidden: bool) -> (LampRecord, Option<Bounds>) {
    record.color = color.to_array();
    if hidden {
        return (record, None);
    }
    let (radius, bounds) = glow(color, record.position.into(), record.shape);
    record.radius = radius;
    (record, bounds)
}

impl Emitter {
    fn record(&self, index: usize, color: Vec3, transform: &Affine3A) -> (LampRecord, Option<Bounds>) {
        let stretch = vec3(
            transform.matrix3.x_axis.length(),
            transform.matrix3.y_axis.length(),
            transform.matrix3.z_axis.length(),
        );
        let scale = stretch.max_element();
        let (center, reach) = (transform.transform_point3(self.center), self.reach * scale);
        let area = self.area * scale * scale;
        let (radius, bounds) = glow(color, center, [reach, area]);
        let record = LampRecord {
            position: center.to_array(),
            radius,
            color: color.to_array(),
            flags: SHINING,
            shape: [reach, area],
            cookie: index as u32,
            profile: NOTHING,
            ..LampRecord::zeroed()
        };
        (record, bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dark_lamp_takes_no_part() {
        let lamp = Lamp::default();
        assert!(lamp.bounds().is_none());
        let lit = Lamp {
            color: Vec3::ONE,
            ..lamp
        };
        assert!(lit.bounds().is_some());
    }

    #[test]
    fn a_dark_material_can_be_lit_again() {
        let emitter = Emitter {
            instance: 0,
            material: 0,
            center: Vec3::ZERO,
            reach: 0.5,
            area: 2.0,
            hidden: false,
        };
        let (dark, _) = emitter.record(0, Vec3::ZERO, &Affine3A::IDENTITY);
        let bright = emitter.record(0, Vec3::ONE, &Affine3A::IDENTITY);
        assert_eq!(recolored(dark, Vec3::ONE, false), bright);
        assert!(bright.1.is_some() && recolored(dark, Vec3::ONE, true).1.is_none());
        assert_eq!(recolored(bright.0, Vec3::ZERO, false), (dark, None));
    }

    #[test]
    fn triangle_shares_grow_to_one() {
        let mut mesh = Mesh::default();
        mesh.quad(
            [[0.0; 3], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            [[0.0; 2]; 4],
            [0.0, 0.0, 1.0],
        );
        let (sums, area) = shares(&mesh);
        assert_eq!((sums, area), (vec![0.5, 1.0], 2.0));
    }
}
