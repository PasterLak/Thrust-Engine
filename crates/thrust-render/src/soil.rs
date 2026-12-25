use crate::guides::{GuideRecord, matrix_rows};
use crate::loading::GeometryRecord;
use thrust_asset::Vertex;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::{Affine3A, Vec3};
use thrust_core::world::Place;
use thrust_core::{Error, Result};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu};
use thrust_scene::{Forest, Globe, Ground, GroundVertex, PATCH_INDICES, PATCH_VERTICES, patch_indices};

const SMALLEST: f64 = 1e-3;
const SOLID: u32 = 1 << 24;
const STEP: f64 = 2e-4;
const HEAD: u64 = size_of::<SoilHead>() as u64;
const SOURCE: usize = PATCH_VERTICES * size_of::<GroundVertex>();
const TARGET: usize = PATCH_VERTICES * size_of::<Vertex>();
pub(crate) const GROUPS: u32 = (PATCH_VERTICES as u32).div_ceil(64);

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SoilHead {
    sources: u64,
    targets: u64,
    globe: u32,
    padding: [u32; 3],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SoilJob {
    way: [f32; 3],
    fades: f32,
    radius: f32,
    slot: u32,
    padding: [u32; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum Pose {
    Unknown,
    Fine,
    Coarse,
    Sliding(f64),
}

struct Patch {
    pose: Pose,
    fresh: bool,
}

pub(crate) struct Soil {
    forest: Option<Forest>,
    globe: usize,
    sources: BufferId,
    records: [BufferId; 2],
    addresses: [u64; 2],
    shapes: Vec<BlasId>,
    places: Vec<u64>,
    first: (usize, u32),
    patches: Vec<Patch>,
    jobs: Vec<SoilJob>,
    pub builds: Vec<BlasId>,
    pub refits: Vec<BlasId>,
    shown: usize,
}

fn pose(away: f64, radius: f64, fades: f64) -> Pose {
    let share = |away: f64| (away * 10.0 / fades - 9.0).clamp(0.0, 1.0);
    match [share(away - radius), share(away + radius)] {
        [_, high] if high <= 0.0 => Pose::Fine,
        [low, _] if low >= 1.0 => Pose::Coarse,
        _ => Pose::Sliding(away / fades),
    }
}

fn rests(old: Pose, new: Pose) -> bool {
    match (old, new) {
        (Pose::Sliding(old), Pose::Sliding(new)) => (old - new).abs() < STEP,
        _ => old == new,
    }
}

impl Soil {
    pub fn new(
        gpu: &mut Gpu,
        room: usize,
        first_guide: usize,
        material: usize,
        geometry: &mut Vec<GeometryRecord>,
    ) -> Result<Self> {
        let indices: Vec<u32> = patch_indices().into_iter().map(u32::from).collect();
        let indices = gpu.create_buffer_with(cast_slice(&indices))?;
        let sources = gpu.create_buffer((room * SOURCE) as u64, BufferKind::Shared)?;
        let targets = gpu.create_buffer_with(&vec![0; room * TARGET])?;
        let first = (first_guide, geometry.len() as u32);
        let (base, list) = (gpu.address(targets)?, gpu.address(indices)?);
        geometry.extend((0..room).map(|slot| GeometryRecord {
            vertices: base + (slot * TARGET) as u64,
            indices: list,
            material: material as u32,
            earlier: 0,
            rest: 0,
        }));
        let parts: Vec<_> = (0..room)
            .map(|slot| {
                [BlasGeometry {
                    vertices: targets,
                    vertex_offset: (slot * TARGET) as u64,
                    vertex_stride: size_of::<Vertex>() as u64,
                    vertex_count: PATCH_VERTICES as u32,
                    indices,
                    index_offset: 0,
                    index_count: PATCH_INDICES as u32,
                    opaque: true,
                }]
            })
            .collect();
        let shapes = gpu.create_dynamic_shapes(parts.iter().map(|part| &part[..]))?;
        let size = HEAD + (room * size_of::<SoilJob>()) as u64;
        let records = [
            gpu.create_buffer(size, BufferKind::Shared)?,
            gpu.create_buffer(size, BufferKind::Shared)?,
        ];
        Ok(Self {
            forest: None,
            globe: 0,
            sources,
            records,
            addresses: [gpu.address(sources)?, base],
            places: shapes.iter().map(|shape| gpu.blas_address(*shape)).collect(),
            shapes,
            first,
            patches: Vec::with_capacity(room),
            jobs: Vec::with_capacity(room),
            builds: Vec::with_capacity(room),
            refits: Vec::with_capacity(room),
            shown: 0,
        })
    }

    pub fn set(&mut self, ground: Option<&Ground>, globe: &Globe) -> Result<()> {
        self.forest = None;
        let Some(ground) = ground else {
            return Ok(());
        };
        if ground.patches > self.places.len() {
            let text = "SceneDesc::ground_patches is smaller than Ground::patches";
            return Err(Error::new("render.room", text));
        }
        self.globe = ground.globe;
        self.patches.clear();
        self.patches.extend((0..ground.patches).map(|_| Patch {
            pose: Pose::Unknown,
            fresh: true,
        }));
        self.forest = Some(Forest::new(ground.clone(), globe.radius)?);
        Ok(())
    }

    pub fn globe(&self) -> Option<usize> {
        self.forest.is_some().then_some(self.globe)
    }

    pub fn is_behind(&self) -> bool {
        self.forest.as_ref().is_some_and(Forest::is_behind)
    }

    pub fn jobs(&self) -> u32 {
        self.jobs.len() as u32
    }

    pub fn hide(&mut self, guides: &mut [GuideRecord]) -> bool {
        let shown = std::mem::take(&mut self.shown);
        guides[self.first.0..][..shown].fill(GuideRecord::zeroed());
        self.jobs.clear();
        self.builds.clear();
        self.refits.clear();
        shown > 0
    }

    pub fn follow(
        &mut self,
        gpu: &mut Gpu,
        (globe, eye): (&Globe, Place),
        head: Vec3,
        guides: &mut [GuideRecord],
        whole: bool,
    ) -> Result<()> {
        let guides = &mut guides[self.first.0..][..self.places.len()];
        guides[..self.shown].fill(GuideRecord::zeroed());
        self.shown = 0;
        self.jobs.clear();
        self.builds.clear();
        self.refits.clear();
        let Some(forest) = &mut self.forest else {
            return Ok(());
        };
        let turn = globe.turn.as_dquat().normalize();
        let eye = turn.inverse() * (eye - globe.place);
        if globe.radius / eye.length().max(1.0) < SMALLEST {
            return Ok(());
        }
        let (sources, patches) = (self.sources, &mut self.patches);
        let write = |slot: usize, values: &[GroundVertex]| {
            patches[slot].fresh = true;
            gpu.write(sources, (slot * SOURCE) as u64, cast_slice(values))
        };
        if whole {
            return forest.finish(eye, write);
        }
        forest.follow(eye, write)?;
        for (shown, guide) in forest.shown().iter().zip(guides) {
            let slot = shown.slot;
            let place = (turn * shown.way + head.as_dvec3()).as_vec3();
            let rows = matrix_rows(&Affine3A::from_rotation_translation(turn.as_quat(), place));
            *guide = GuideRecord {
                now: rows,
                before: rows,
                packed: (self.first.1 + slot as u32) | SOLID,
                tint: [128; 4],
                blas: self.places[slot],
            };
            self.shown += 1;
            let patch = &mut self.patches[slot];
            let pose = pose(shown.way.length(), shown.radius, shown.fades);
            if !patch.fresh && rests(patch.pose, pose) {
                continue;
            }
            patch.pose = pose;
            let list = if std::mem::take(&mut patch.fresh) {
                &mut self.builds
            } else {
                &mut self.refits
            };
            list.push(self.shapes[slot]);
            self.jobs.push(SoilJob {
                way: shown.way.as_vec3().to_array(),
                fades: shown.fades as f32,
                radius: shown.radius as f32,
                slot: slot as u32,
                padding: [0; 2],
            });
        }
        Ok(())
    }

    pub fn upload(&mut self, gpu: &mut Gpu, slot_of: impl Fn(usize) -> usize) -> Result<()> {
        if self.forest.is_none() || self.shown == 0 {
            return Ok(());
        }
        let buffer = self.records[gpu.frame_slot()];
        let head = SoilHead {
            sources: self.addresses[0],
            targets: self.addresses[1],
            globe: slot_of(self.globe) as u32,
            padding: [0; 3],
        };
        gpu.write(buffer, 0, bytes_of(&head))?;
        gpu.write(buffer, HEAD, cast_slice(&self.jobs))
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        if self.forest.is_none() || self.shown == 0 {
            return Ok(0);
        }
        gpu.address(self.records[gpu.frame_slot()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_patches_that_change_shape_are_built_again() {
        assert!(pose(100.0, 50.0, 400.0) == Pose::Fine);
        assert!(pose(900.0, 50.0, 400.0) == Pose::Coarse);
        let sliding = pose(380.0, 50.0, 400.0);
        assert!(sliding == Pose::Sliding(380.0 / 400.0));
        assert!(rests(sliding, pose(380.01, 50.0, 400.0)));
        assert!(!rests(sliding, pose(381.0, 50.0, 400.0)));
        assert!(!rests(sliding, Pose::Fine));
        assert!(rests(Pose::Fine, Pose::Fine));
    }
}
