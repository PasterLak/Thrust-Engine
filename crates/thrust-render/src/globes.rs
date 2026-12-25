use thrust_core::Result;
use thrust_core::world::Place;
use thrust_gpu::{BufferId, BufferKind, Gpu};
use thrust_scene::{GlobeData, GlobeTable, Space};

pub(crate) struct Globes {
    table: GlobeTable,
    buffers: [BufferId; 2],
}

impl Globes {
    pub fn new(gpu: &mut Gpu) -> Result<Self> {
        let size = size_of::<GlobeData>() as u64;
        let mut buffer = || gpu.create_buffer(size, BufferKind::Shared);
        Ok(Self {
            table: GlobeTable::default(),
            buffers: [buffer()?, buffer()?],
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
        let slot = gpu.frame_slot();
        match self.table.arrange(eye) {
            Some(bytes) => gpu.write(self.buffers[slot], 0, bytes),
            None => Ok(()),
        }
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }

    pub fn release(self, gpu: &mut Gpu) -> Result<()> {
        self.buffers
            .into_iter()
            .try_for_each(|buffer| gpu.release_buffer(buffer))
    }
}
