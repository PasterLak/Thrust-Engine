use thrust_core::math::{DVec3, IVec3, ivec3};

pub const CHUNK: i32 = 32;
pub(crate) const COUNT: usize = (CHUNK * CHUNK * CHUNK) as usize;
pub(crate) const STEPS: f32 = 32.0;
pub(crate) const DEEP: f32 = 127.0 / STEPS;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub distance: f32,
    pub kind: u8,
}

pub trait Ground: Send + Sync {
    fn sample(&self, place: DVec3) -> Sample;

    fn steepness(&self) -> f32 {
        2.0
    }
}

impl<F: Fn(DVec3) -> Sample + Send + Sync> Ground for F {
    fn sample(&self, place: DVec3) -> Sample {
        self(place)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Grain {
    pub depth: i8,
    pub kind: u8,
}

impl Grain {
    pub fn new(sample: Sample, size: f32) -> Self {
        let mut grain = Self {
            depth: 0,
            kind: sample.kind,
        };
        grain.set(sample.distance / size);
        grain
    }

    pub fn set(&mut self, voxels: f32) {
        self.depth = (voxels * STEPS).round().clamp(-127.0, 127.0) as i8;
    }

    pub fn voxels(self) -> f32 {
        f32::from(self.depth) / STEPS
    }

    pub fn is_solid(self) -> bool {
        self.depth < 0
    }

    pub fn share(self) -> f32 {
        (0.5 - self.voxels()).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub level: u8,
    pub at: IVec3,
}

impl Key {
    pub fn scale(self) -> i32 {
        1 << self.level
    }

    pub(crate) fn overlaps(self, other: Self) -> bool {
        let (fine, coarse) = if self.level < other.level {
            (self, other)
        } else {
            (other, self)
        };
        fine.at >> i32::from(coarse.level - fine.level) == coarse.at
    }
}

pub(crate) type Chunk = Box<[Grain]>;

pub(crate) fn home(voxel: IVec3) -> IVec3 {
    voxel.div_euclid(IVec3::splat(CHUNK))
}

pub(crate) fn slot(voxel: IVec3) -> usize {
    let part = voxel.rem_euclid(IVec3::splat(CHUNK));
    (part.x + CHUNK * (part.y + CHUNK * part.z)) as usize
}

pub(crate) fn place(voxel: IVec3, size: f32) -> DVec3 {
    voxel.as_dvec3() * f64::from(size)
}

pub(crate) fn between(low: IVec3, high: IVec3) -> impl Iterator<Item = IVec3> {
    (low.z..=high.z)
        .flat_map(move |z| (low.y..=high.y).flat_map(move |y| (low.x..=high.x).map(move |x| ivec3(x, y, z))))
}

pub(crate) fn generate(ground: &dyn Ground, key: IVec3, size: f32) -> Chunk {
    let low = key * CHUNK;
    between(low, low + IVec3::splat(CHUNK - 1))
        .map(|voxel| Grain::new(ground.sample(place(voxel, size)), size))
        .collect()
}
