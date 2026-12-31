use crate::groups::{Groups, Kind, Part};
use crate::raw::{Gpu, Group, RawBuffer, object};
use bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::math::Mat4;

const STEP: usize = 256;
const PAGE: usize = 1 << 18;
const UNIFORM: u32 = 64 | 8;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct Call {
    pub lens: Mat4,
    pub rows: [[f32; 4]; 4],
    pub morphs: [i32; 4],
    pub cascade: i32,
    pub spare: [i32; 3],
}

struct Page {
    buffer: RawBuffer,
    group: Group,
    bytes: Vec<u8>,
}

pub(crate) struct Calls {
    pages: Vec<Page>,
    used: usize,
}

impl Call {
    pub fn new() -> Self {
        Self {
            cascade: -1,
            ..Self::zeroed()
        }
    }
}

impl Page {
    fn new(gpu: &Gpu, groups: &Groups) -> Self {
        let buffer = gpu.create_buffer(&object([
            ("size", (PAGE as f64).into()),
            ("usage", UNIFORM.into()),
        ]));
        let part = Part::Bytes(0, &buffer, size_of::<Call>());
        let group = groups.make(Kind::Call, &[(0, part)]);
        Self {
            group,
            buffer,
            bytes: Vec::with_capacity(PAGE),
        }
    }
}

impl Calls {
    pub fn new(gpu: &Gpu, groups: &Groups) -> Self {
        Self {
            pages: vec![Page::new(gpu, groups)],
            used: 0,
        }
    }

    pub fn push(&mut self, gpu: &Gpu, groups: &Groups, call: &Call) -> (&Group, u32) {
        if self.pages[self.used].bytes.len() + STEP > PAGE {
            self.used += 1;
            if self.used == self.pages.len() {
                self.pages.push(Page::new(gpu, groups));
            }
        }
        let page = &mut self.pages[self.used];
        let start = page.bytes.len();
        page.bytes.extend_from_slice(bytes_of(call));
        page.bytes.resize(start + STEP, 0);
        (&page.group, start as u32)
    }

    pub fn send(&mut self, gpu: &Gpu) {
        for page in &mut self.pages[..=self.used] {
            if !page.bytes.is_empty() {
                gpu.queue().write_buffer(&page.buffer, 0.0, &page.bytes);
                page.bytes.clear();
            }
        }
        self.used = 0;
    }

    pub fn bytes(&self) -> usize {
        self.pages.len() * PAGE
    }
}
