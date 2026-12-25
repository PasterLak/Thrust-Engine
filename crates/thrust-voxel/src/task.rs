use crate::chunk::{CHUNK, Chunk, Grain, Ground, between, home, place, slot};
use crate::net::{SPAN, net};
use std::sync::Arc;
use thrust_asset::Mesh;
use thrust_core::math::{DVec3, IVec3, Vec3, ivec3};

pub struct Task {
    pub(crate) key: IVec3,
    pub(crate) version: u32,
    pub(crate) size: f32,
    pub(crate) ground: Arc<dyn Ground>,
    pub(crate) near: [Option<Arc<Chunk>>; 27],
}

pub struct Built {
    pub key: IVec3,
    pub corner: DVec3,
    pub parts: Vec<(u8, Mesh)>,
    pub(crate) version: u32,
}

pub type Solid = (Vec<Vec3>, Vec<[u32; 3]>);

impl Built {
    pub fn solid(&self) -> Option<Solid> {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for (_, mesh) in &self.parts {
            let first = points.len() as u32;
            points.extend(mesh.vertices.iter().map(|vertex| Vec3::from(vertex.position)));
            let (own, _) = mesh.indices.as_chunks::<3>();
            triangles.extend(own.iter().map(|triangle| triangle.map(|index| first + index)));
        }
        (!triangles.is_empty()).then_some((points, triangles))
    }
}

pub(crate) fn around() -> impl Iterator<Item = IVec3> {
    between(IVec3::NEG_ONE, IVec3::ONE)
}

impl Task {
    pub fn key(&self) -> IVec3 {
        self.key
    }

    pub fn build(&self) -> Built {
        let corner = place(self.key * CHUNK, self.size);
        let parts = if self.is_even() {
            Vec::new()
        } else {
            let low = self.key * CHUNK - IVec3::ONE;
            let high = low + IVec3::splat(SPAN as i32 - 1);
            let grains: Vec<Grain> = between(low, high).map(|voxel| self.grain(voxel)).collect();
            net(&grains, self.size, corner)
        };
        Built {
            key: self.key,
            corner,
            parts,
            version: self.version,
        }
    }

    fn grain(&self, voxel: IVec3) -> Grain {
        let side = home(voxel) - self.key + IVec3::ONE;
        let near = &self.near[(side.x + 3 * (side.y + 3 * side.z)) as usize];
        match near {
            Some(chunk) => chunk[slot(voxel)],
            None => Grain::new(self.ground.sample(place(voxel, self.size)), self.size),
        }
    }

    fn is_even(&self) -> bool {
        let half = (CHUNK / 2) as f32 + 1.0;
        let middle = self.key * CHUNK + ivec3(1, 1, 1) * (CHUNK / 2);
        let distance = self.ground.sample(place(middle, self.size)).distance.abs();
        self.near.iter().all(Option::is_none)
            && distance > half * 3.0_f32.sqrt() * self.size * self.ground.steepness()
    }
}
