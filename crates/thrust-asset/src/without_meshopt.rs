use std::marker::PhantomData;
use std::ops::BitOr;
use thrust_core::Error;

pub struct VertexDataAdapter<'a>(PhantomData<&'a [u8]>);

pub enum SimplifyOptions {
    LockBorder,
    Prune,
    ErrorAbsolute,
    None,
}

impl BitOr for SimplifyOptions {
    type Output = Self;

    fn bitor(self, _: Self) -> Self {
        self
    }
}

pub struct Meshlet {
    pub vertices: &'static [u32],
    pub triangles: &'static [u8],
}

impl VertexDataAdapter<'_> {
    pub fn new(_: &[u8], _: usize, _: usize) -> Result<Self, Error> {
        Err(Error::new("asset.mesh", "meshes are prepared on the computer"))
    }
}

pub fn build_meshlets(_: &[u32], _: &VertexDataAdapter, _: usize, _: usize, _: f32) -> Vec<Meshlet> {
    Vec::new()
}

pub fn simplify(
    indices: &[u32],
    _: &VertexDataAdapter,
    _: usize,
    _: f32,
    _: SimplifyOptions,
    _: Option<&mut f32>,
) -> Vec<u32> {
    indices.to_vec()
}

pub fn simplify_sloppy(
    indices: &[u32],
    _: &VertexDataAdapter,
    _: usize,
    _: f32,
    _: Option<&mut f32>,
) -> Vec<u32> {
    indices.to_vec()
}

#[allow(clippy::too_many_arguments)]
pub fn simplify_with_attributes_and_locks(
    indices: &[u32],
    _: &VertexDataAdapter,
    _: &[f32],
    _: &[f32],
    _: usize,
    _: &[bool],
    _: usize,
    _: f32,
    _: SimplifyOptions,
    _: Option<&mut f32>,
) -> Vec<u32> {
    indices.to_vec()
}
