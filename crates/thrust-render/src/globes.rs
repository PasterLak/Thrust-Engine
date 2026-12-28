use crate::turns::Turns;
use thrust_core::Result;
use thrust_core::world::Place;
use thrust_gpu::{BufferKind, Gpu};
use thrust_scene::{GlobeData, GlobeTable, Space};

pub(crate) struct Globes {
    table: GlobeTable,
    buffers: Turns,
}

impl Globes {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let size = size_of::<GlobeData>() as u64;
        Ok(Self {
            table: GlobeTable::default(),
            buffers: Turns::new(gpu, size, BufferKind::Shared)?,
        })
    }

    pub fn set(&mut self, space: &Space) -> Result<()> {
        self.table.set(Some(space))
    }

    pub fn space(&self) -> Option<&Space> {
        self.table.space()
    }

    pub fn slot(&self, globe: usize) -> usize {
        self.table.slot(globe)
    }

    pub fn count(&self) -> u32 {
        self.table.count() as u32
    }

    pub fn air(&self) -> f32 {
        self.table.air()
    }

    pub fn upload(&mut self, gpu: &mut Gpu, eye: Place) -> Result<()> {
        match self.table.arrange(eye) {
            Some(bytes) => gpu.write(self.buffers.now(gpu), 0, bytes),
            None => Ok(()),
        }
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        self.buffers.address(gpu)
    }

    pub fn release(self, gpu: &mut Gpu) -> Result<()> {
        self.buffers.release(gpu)
    }
}
