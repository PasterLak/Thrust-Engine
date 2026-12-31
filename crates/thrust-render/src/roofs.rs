use crate::frame::FrameData;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, ImageDesc, ImageId};

const LISTS: usize = 2;
const LIMIT: u32 = 1 << 17;
const CANDIDATES: u32 = 1 << 17;
const ITEM_BYTES: u64 = 8;
const ROW: u32 = 256;
pub(crate) const SIZE: u32 = 1024;
const REACH: f32 = 128.0;
const LOW: f32 = -100.0;
const HEIGHT: f32 = 400.0;
const PERIOD: u32 = 64;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct RoofHead {
    groups: [u32; 4],
    draws: [[u32; 3]; LISTS],
    drawn: [u32; LISTS],
    pub(crate) rows: [[f32; 4]; 3],
    texel: f32,
    scale: f32,
    map: u32,
    candidate_count: u32,
    items: u64,
    candidates: u64,
    limit: u32,
    candidate_limit: u32,
}

pub(crate) struct Roofs {
    pub work: BufferId,
    pub map: ImageId,
    pub due: bool,
    pub(crate) head: RoofHead,
    fresh: bool,
}

impl Roofs {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let head_bytes = size_of::<RoofHead>() as u64;
        let item_bytes = u64::from(LIMIT) * ITEM_BYTES;
        let bytes = head_bytes + item_bytes + u64::from(CANDIDATES) * ITEM_BYTES;
        let work = gpu.create_buffer(bytes, BufferKind::Device)?;
        let map = gpu.create_image(ImageDesc {
            width: SIZE,
            height: SIZE,
            mips: 1,
            format: Format::Depth32Float,
        })?;
        let scale = 1.0 / REACH;
        let head = RoofHead {
            groups: [0, 1, 1, 0],
            draws: [[ROW, 0, 1]; LISTS],
            rows: [
                [scale, 0.0, 0.0, 0.0],
                [0.0, 0.0, scale, 0.0],
                [0.0, 1.0 / HEIGHT, 0.0, -LOW / HEIGHT],
            ],
            texel: REACH * 2.0 / SIZE as f32,
            scale,
            map: map.slot(),
            items: gpu.address(work)? + head_bytes,
            candidates: gpu.address(work)? + head_bytes + item_bytes,
            limit: LIMIT,
            candidate_limit: CANDIDATES,
            ..RoofHead::zeroed()
        };
        Ok(Self {
            work,
            map,
            due: true,
            head,
            fresh: true,
        })
    }

    pub fn aim(&mut self, data: &FrameData) {
        let weather = data.rain + data.wetness + data.snow + data.snowfall > 0.0;
        let turn = weather && data.index.is_multiple_of(PERIOD);
        self.due = std::mem::take(&mut self.fresh) || data.reset != 0 || turn;
    }

    pub fn head(&self) -> &[u8] {
        bytes_of(&self.head)
    }

    pub fn draws() -> [u64; LISTS] {
        let first = std::mem::offset_of!(RoofHead, draws);
        std::array::from_fn(|list| (first + list * size_of::<[u32; 3]>()) as u64)
    }
}
