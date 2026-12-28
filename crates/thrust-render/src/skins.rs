use crate::guides::matrix_rows;
use crate::loading::GeometryRecord;
use crate::scene::{SceneDesc, Skin};
use crate::turns::COPIES;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;
use thrust_asset::{Influence, MorphDelta};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Affine3A;
use thrust_core::{Error, Result};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu, Uploader};

const BONE_BYTES: usize = 48;
const MORPH_BYTES: usize = 8;
const GROUP: u32 = 64;
const SETTLING: u8 = 2;
const FRESH: u32 = 1 << 31;
const REBUILT_A_FRAME: u32 = 12_000;
const HAIR_GOES_FIRST: u32 = 25;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SkinRecord {
    rest: u64,
    influences: u64,
    morphs: u64,
    target: u64,
    bones: [u64; COPIES],
    count: u32,
    earlier: u32,
    bone_count: u32,
    first_morph: u32,
    morph_count: u32,
    padding: [u32; 3],
}

pub struct Actor<'a> {
    pub bones: &'a mut [Affine3A],
    pub morphs: &'a mut [f32],
}

struct Member {
    instance: usize,
    bones: Range<usize>,
    morphs: Range<usize>,
    records: Range<usize>,
    offset: u64,
    blas: BlasId,
    geometry: u32,
    rebuild_share: u32,
    stale: u8,
    fresh: bool,
}

struct Waiting {
    instance: usize,
    skin: usize,
    first_geometry: u32,
    shapes: Vec<BlasGeometry>,
}

#[derive(Default)]
pub(crate) struct Cast {
    waiting: Vec<Waiting>,
    records: Vec<SkinRecord>,
    shared: HashMap<usize, Vec<[u64; 2]>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Job {
    pub record: u32,
    pub groups: u32,
    pub active: u32,
}

pub(crate) struct Actors {
    members: Vec<Member>,
    bones: Vec<Affine3A>,
    morphs: Vec<f32>,
    counts: Vec<u32>,
    records: BufferId,
    buffers: [BufferId; COPIES],
    scratch: Vec<u8>,
    pub jobs: Vec<Job>,
    pub refits: Vec<BlasId>,
    sizes: Vec<u32>,
    pub rebuild: Option<BlasId>,
    turn: usize,
    saved: u32,
}

fn affords(saved: &mut u32, triangles: u32) -> bool {
    *saved += REBUILT_A_FRAME;
    let ready = *saved >= triangles;
    if ready {
        *saved = (*saved - triangles).min(REBUILT_A_FRAME);
    }
    ready
}

pub(crate) fn skins_by_mesh(desc: &SceneDesc) -> Result<HashMap<usize, usize>> {
    let mut found = HashMap::new();
    for (index, skin) in desc.skins.iter().enumerate() {
        let bad = |text: &str| Err(Error::new("render.skin", format!("mesh {}: {text}", skin.mesh)));
        let Some(mesh) = desc.meshes.get(skin.mesh) else {
            return bad("does not exist");
        };
        if mesh.flexible {
            return bad("a flexible mesh cannot have a skin");
        }
        if mesh.parts.len() != skin.parts.len() {
            return bad("the skin needs one entry per part");
        }
        for ((_, part), skinned) in mesh.parts.iter().zip(&skin.parts) {
            let count = part.vertices.len();
            if skinned.influences.len() != count || skinned.morphs.iter().any(|target| target.len() != count)
            {
                return bad("influences and morph targets need one entry per vertex");
            }
            let bones = skinned.influences.iter().flat_map(|influence| influence.binds);
            if bones.map(usize::from).max() >= Some(skin.bones) {
                return bad("a vertex names a missing bone");
            }
            if skinned.first_morph + skinned.morphs.len() > skin.morphs {
                return bad("a part has more morph targets than the skin");
            }
        }
        if found.insert(skin.mesh, index).is_some() {
            return bad("has two skins");
        }
    }
    Ok(found)
}

fn share(gpu: &mut Gpu, uploader: &mut Uploader, skin: &Skin) -> Result<Vec<[u64; 2]>> {
    skin.parts
        .iter()
        .map(|part| {
            let influences: &[u8] = bytemuck::cast_slice::<Influence, u8>(&part.influences);
            let targets = part.morphs.iter();
            let targets = targets.map(|target| bytemuck::cast_slice::<MorphDelta, u8>(target));
            let slices: Vec<_> = std::iter::once(influences).chain(targets).collect();
            let buffer = uploader.buffer(gpu, &slices)?;
            let start = gpu.address(buffer)?;
            Ok([start, start + influences.len() as u64])
        })
        .collect()
}

impl Cast {
    pub fn add(
        &mut self,
        gpu: &mut Gpu,
        uploader: &mut Uploader,
        desc: &SceneDesc,
        [instance, skin]: [usize; 2],
        geometry: &mut Vec<GeometryRecord>,
        (source, shapes): (u32, &[BlasGeometry]),
    ) -> Result<u32> {
        let details = &desc.skins[skin];
        let shared = match self.shared.entry(skin) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(empty) => empty.insert(share(gpu, uploader, details)?),
        };
        let mesh = &desc.meshes[details.mesh];
        let earlier: Vec<Vec<[f32; 3]>> = mesh
            .parts
            .iter()
            .map(|(_, part)| part.vertices.iter().map(|vertex| vertex.position).collect())
            .collect();
        let slices: Vec<&[u8]> = mesh
            .parts
            .iter()
            .zip(&earlier)
            .flat_map(|((_, part), earlier)| {
                [
                    bytemuck::cast_slice(&part.vertices[..]),
                    bytemuck::cast_slice(&earlier[..]),
                ]
            })
            .collect();
        let buffer = uploader.buffer(gpu, &slices)?;
        let base = gpu.address(buffer)?;
        let first_geometry = geometry.len() as u32;
        let mut offset = 0;
        let mut own = Vec::with_capacity(shapes.len());
        for (index, (part, shape)) in details.parts.iter().zip(shapes).enumerate() {
            let rest = geometry[source as usize + index];
            let bytes = slices[index * 2].len() as u64;
            geometry.push(GeometryRecord {
                vertices: base + offset,
                earlier: bytes as u32,
                rest: rest.vertices,
                ..rest
            });
            let [influences, morphs] = shared[index];
            self.records.push(SkinRecord {
                rest: rest.vertices,
                influences,
                morphs,
                target: base + offset,
                bones: [0; COPIES],
                count: shape.vertex_count,
                earlier: bytes as u32,
                bone_count: details.bones as u32,
                first_morph: part.first_morph as u32,
                morph_count: part.morphs.len() as u32,
                padding: [0; 3],
            });
            own.push(BlasGeometry {
                vertices: buffer,
                vertex_offset: offset,
                ..*shape
            });
            offset += bytes + slices[index * 2 + 1].len() as u64;
        }
        self.waiting.push(Waiting {
            instance,
            skin,
            first_geometry,
            shapes: own,
        });
        Ok(first_geometry)
    }

    pub fn finish(mut self, gpu: &mut Gpu, desc: &SceneDesc) -> Result<Actors> {
        let (mut bones, mut morphs, mut record, mut offset) = (0, 0, 0, 0);
        let mut members = Vec::with_capacity(self.waiting.len());
        let shapes = self.waiting.iter().map(|waiting| &waiting.shapes[..]);
        let shapes = gpu.create_dynamic_shapes(shapes)?;
        for (waiting, blas) in self.waiting.iter().zip(shapes) {
            let skin = &desc.skins[waiting.skin];
            let parts = skin.parts.len();
            let hairy = |(material, _): &(usize, _)| {
                desc.materials
                    .get(*material)
                    .is_some_and(|material| material.hair)
            };
            let hairy = desc.meshes[skin.mesh].parts.iter().any(hairy);
            let triangles: u32 = waiting.shapes.iter().map(|shape| shape.index_count / 3).sum();
            members.push(Member {
                instance: waiting.instance,
                bones: bones..bones + skin.bones,
                morphs: morphs..morphs + skin.morphs,
                records: record..record + parts,
                offset,
                blas,
                geometry: waiting.first_geometry,
                rebuild_share: if hairy {
                    triangles / HAIR_GOES_FIRST
                } else {
                    triangles
                },
                stale: SETTLING,
                fresh: false,
            });
            bones += skin.bones;
            morphs += skin.morphs;
            record += parts;
            offset += ((skin.bones * BONE_BYTES + skin.morphs * MORPH_BYTES) as u64).next_multiple_of(16);
        }
        let buffers = [
            gpu.create_buffer(offset.max(16), BufferKind::Upload)?,
            gpu.create_buffer(offset.max(16), BufferKind::Upload)?,
        ];
        let addresses = [gpu.address(buffers[0])?, gpu.address(buffers[1])?];
        for member in &members {
            for record in &mut self.records[member.records.clone()] {
                record.bones = addresses.map(|address| address + member.offset);
            }
        }
        let counts = self.records.iter().map(|record| record.count).collect();
        let largest = members
            .iter()
            .map(|member| member.bones.len() * BONE_BYTES + member.morphs.len() * MORPH_BYTES)
            .max()
            .unwrap_or(0);
        if self.records.is_empty() {
            self.records.push(SkinRecord::zeroed());
        }
        Ok(Actors {
            records: gpu.create_buffer_with(bytemuck::cast_slice(&self.records))?,
            buffers,
            bones: vec![Affine3A::IDENTITY; bones],
            morphs: vec![0.0; morphs],
            scratch: Vec::with_capacity(largest),
            jobs: Vec::with_capacity(record),
            refits: Vec::with_capacity(members.len()),
            sizes: Vec::with_capacity(members.len()),
            rebuild: None,
            turn: 0,
            saved: 0,
            counts,
            members,
        })
    }
}

impl Actors {
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    pub fn shape(&self, instance: usize) -> Option<(BlasId, u32)> {
        let member = &self.members[self.find(instance)?];
        Some((member.blas, member.geometry))
    }

    fn find(&self, instance: usize) -> Option<usize> {
        self.members
            .binary_search_by_key(&instance, |member| member.instance)
            .ok()
    }

    pub fn actor(&mut self, instance: usize) -> Option<Actor<'_>> {
        let index = self.find(instance)?;
        let member = &mut self.members[index];
        member.stale = SETTLING;
        Some(Actor {
            bones: &mut self.bones[member.bones.clone()],
            morphs: &mut self.morphs[member.morphs.clone()],
        })
    }

    pub fn guise(&mut self, instance: usize, fresh: bool) -> Option<Actor<'_>> {
        let index = self.find(instance)?;
        self.members[index].fresh |= fresh;
        self.actor(instance)
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.records)
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.jobs.clear();
        self.refits.clear();
        self.sizes.clear();
        self.rebuild = None;
        let buffer = self.buffers[gpu.frame_slot()];
        for member in &mut self.members {
            if member.stale == 0 {
                continue;
            }
            self.scratch.clear();
            for bone in &self.bones[member.bones.clone()] {
                self.scratch
                    .extend_from_slice(bytemuck::cast_slice(&matrix_rows(bone)));
            }
            let mut active = 0;
            let first = if std::mem::take(&mut member.fresh) {
                FRESH
            } else {
                0
            };
            for (target, weight) in self.morphs[member.morphs.clone()].iter().enumerate() {
                if *weight != 0.0 {
                    active += 1;
                    self.scratch
                        .extend_from_slice(bytemuck::cast_slice(&[target as u32, weight.to_bits()]));
                }
            }
            gpu.write(buffer, member.offset, &self.scratch)?;
            self.jobs.extend(member.records.clone().map(|record| Job {
                record: record as u32,
                groups: self.counts[record].div_ceil(GROUP),
                active: active | first,
            }));
            if member.stale == SETTLING {
                self.refits.push(member.blas);
                self.sizes.push(member.rebuild_share);
            }
            member.stale -= 1;
        }
        let next = self.turn % self.refits.len().max(1);
        let size = self.sizes.get(next).copied();
        if size.is_some_and(|size| affords(&mut self.saved, size)) {
            self.turn = next + 1;
            self.rebuild = Some(self.refits.swap_remove(next));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_bodies_are_built_again_less_often() {
        let count = |triangles: u32| {
            let mut saved = 0;
            (0..1000).filter(|_| affords(&mut saved, triangles)).count()
        };
        assert_eq!(count(3000), 1000);
        assert_eq!(count(REBUILT_A_FRAME * 8), 125);
    }
}
