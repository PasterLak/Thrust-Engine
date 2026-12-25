use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu};

const COPIES: usize = 2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct DressRecord {
    values: [f32; 8],
    shader: u32,
    spare: [u32; 3],
}

pub(crate) struct Dresses {
    records: Vec<DressRecord>,
    buffers: [BufferId; COPIES],
    stale: u8,
}

impl Dresses {
    pub fn new(gpu: &mut Gpu, materials: usize) -> Result<Self> {
        let records = vec![DressRecord::zeroed(); materials.max(1)];
        let bytes = size_of_val(records.as_slice()) as u64;
        Ok(Self {
            buffers: [
                gpu.create_buffer(bytes, BufferKind::Shared)?,
                gpu.create_buffer(bytes, BufferKind::Shared)?,
            ],
            records,
            stale: COPIES as u8,
        })
    }

    pub fn set(&mut self, material: usize, shader: u32, values: [f32; 8]) -> Result<()> {
        let missing = || Error::new("render.material", format!("there is no material {material}"));
        let record = self.records.get_mut(material).ok_or_else(missing)?;
        (record.shader, record.values) = (shader, values);
        self.stale = COPIES as u8;
        Ok(())
    }

    pub fn write(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.stale > 0 {
            gpu.write(self.buffers[gpu.frame_slot()], 0, cast_slice(&self.records))?;
            self.stale -= 1;
        }
        Ok(())
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }
}
