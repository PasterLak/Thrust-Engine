use crate::chunk::{CHUNK, Chunk, DEEP, Grain, Ground, Key, between, home, place, slot};
use crate::net::{Grid, Look, net};
use std::sync::Arc;
use thrust_asset::Mesh;
use thrust_core::math::{DVec3, IVec3, Vec3};

const BLOCK: i32 = 4;

pub struct Task {
    pub(crate) key: Key,
    pub(crate) version: u32,
    pub(crate) size: f32,
    pub(crate) margin: i32,
    pub(crate) look: Look,
    pub(crate) ground: Arc<dyn Ground>,
    pub(crate) known: Vec<(IVec3, Arc<Chunk>)>,
}

pub struct Built {
    pub key: Key,
    pub corner: DVec3,
    pub parts: Vec<(u8, Mesh)>,
    pub(crate) cores: Vec<usize>,
    pub(crate) version: u32,
}

pub type Solid = (Vec<Vec3>, Vec<[u32; 3]>);

impl Built {
    pub fn solid(&self) -> Option<Solid> {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for ((_, mesh), core) in self.parts.iter().zip(&self.cores) {
            let first = points.len() as u32;
            points.extend(mesh.vertices.iter().map(|vertex| Vec3::from(vertex.position)));
            let (own, _) = mesh.indices[..*core].as_chunks::<3>();
            triangles.extend(own.iter().map(|triangle| triangle.map(|index| first + index)));
        }
        (!triangles.is_empty()).then_some((points, triangles))
    }
}

impl Task {
    pub fn key(&self) -> Key {
        self.key
    }

    fn step(&self) -> f32 {
        self.size * self.key.scale() as f32
    }

    pub fn build(&self) -> Built {
        let size = self.step();
        let corner = place(self.key.at * CHUNK, size);
        let (parts, cores) = if self.is_even() {
            Default::default()
        } else {
            let span = IVec3::splat(CHUNK + 2 + 2 * self.margin);
            let low = self.key.at * CHUNK - 1 - self.margin;
            let grains = self.grains(low, span);
            let finer =
                |place: Vec3, normal: Vec3| self.finer_kind(corner + place.as_dvec3(), normal.as_dvec3());
            let grid = Grid {
                grains: &grains,
                span,
                margin: self.margin,
                size,
                corner,
                look: self.look,
                finer: (self.key.level > 0).then_some(&finer),
            };
            net(&grid)
        };
        Built {
            key: self.key,
            corner,
            parts,
            cores,
            version: self.version,
        }
    }

    fn grains(&self, low: IVec3, span: IVec3) -> Vec<Grain> {
        let mut grains = vec![Grain::default(); span.element_product() as usize];
        let mut near = (IVec3::MAX, None);
        for block in between(IVec3::ZERO, (span - 1) / BLOCK) {
            let from = low + block * BLOCK;
            let to = (from + BLOCK - 1).min(low + span - 1);
            let far = self.far(from, to);
            for voxel in between(from, to) {
                let at = voxel - low;
                let grain = &mut grains[(at.x + span.x * (at.y + span.y * at.z)) as usize];
                if let Some(far) = far {
                    *grain = far;
                    continue;
                }
                let at = home(voxel * self.key.scale());
                if near.0 != at {
                    near = (at, self.chunk(at));
                }
                *grain = self.grain(voxel, near.1);
            }
        }
        grains
    }

    fn far(&self, from: IVec3, to: IVec3) -> Option<Grain> {
        let scale = self.key.scale();
        if !self.known.is_empty()
            && between(home(from * scale), home(to * scale)).any(|at| self.chunk(at).is_some())
        {
            return None;
        }
        let step = self.step();
        let middle = (from + to).as_dvec3() * 0.5 * f64::from(step);
        let sample = self.ground.sample(middle);
        let reach = (to - from).as_vec3().length() * 0.5;
        let least = (reach * self.ground.steepness() + DEEP + 0.1) * step;
        (sample.distance.abs() > least).then(|| Grain::new(sample, step))
    }

    fn chunk(&self, at: IVec3) -> Option<&Chunk> {
        let place = self
            .known
            .binary_search_by_key(&at.to_array(), |(known, _)| known.to_array());
        place.ok().map(|index| &*self.known[index].1)
    }

    fn grain(&self, voxel: IVec3, chunk: Option<&Chunk>) -> Grain {
        let sample = || Grain::new(self.ground.sample(place(voxel, self.step())), self.step());
        let Some(chunk) = chunk else {
            return sample();
        };
        let scale = self.key.scale();
        let mut grain = chunk[slot(voxel * scale)];
        if scale > 1 {
            let depth = grain.voxels();
            let whole = sample();
            if depth.abs() < DEEP || whole.is_solid() != grain.is_solid() {
                grain.set(depth / scale as f32);
            } else {
                grain.depth = whole.depth;
            }
        }
        grain
    }

    fn finer_kind(&self, place: DVec3, normal: DVec3) -> u8 {
        let under = place - normal * f64::from(self.size) * 0.5;
        let voxel = (under / f64::from(self.size)).round().as_ivec3();
        match self.chunk(home(voxel)) {
            Some(chunk) => chunk[slot(voxel)].kind,
            None => {
                let above = f64::from(self.ground.sample(place).distance);
                self.ground.sample(under - normal * above).kind
            }
        }
    }

    fn is_even(&self) -> bool {
        let half = (CHUNK / 2 + 1 + self.margin) as f32;
        let middle = self.key.at * CHUNK + CHUNK / 2;
        let distance = self.ground.sample(place(middle, self.step())).distance.abs();
        self.known.is_empty() && distance > half * 3.0_f32.sqrt() * self.step() * self.ground.steepness()
    }
}
