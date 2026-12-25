use crate::backend::{Backend, BufferKind, BufferUse};
use crate::scene::COPIES;
use thrust_core::Result;
use thrust_core::world::Place;
use thrust_scene::{GlobeData, GlobeTable, Space};

pub(crate) struct Globes<B: Backend> {
    table: GlobeTable,
    buffers: Vec<B::Buffer>,
}

impl<B: Backend> Globes<B> {
    pub fn new(device: &B) -> Result<Self> {
        let size = size_of::<GlobeData>();
        let buffers = (0..COPIES).map(|_| device.buffer(BufferKind::Uniforms, size, BufferUse::PerFrame));
        Ok(Self {
            table: GlobeTable::default(),
            buffers: buffers.collect::<Result<_>>()?,
        })
    }

    pub fn set(&mut self, space: Option<&Space>) -> Result<()> {
        self.table.set(space)
    }

    pub fn space(&self) -> Option<&Space> {
        self.table.space()
    }

    pub fn slot(&self, globe: usize) -> usize {
        self.table.slot(globe)
    }

    pub fn place(&self, ground: usize) -> [f32; 4] {
        if self.space().is_none() {
            return [0.0, 1.0, 0.0, 0.0];
        }
        let (count, slot) = (self.table.count() as f32, self.slot(ground) as f32);
        [count, self.table.air(), 1.0, slot]
    }

    pub fn write(&mut self, device: &B, copy: usize, eye: Place) -> Result<()> {
        match self.table.arrange(eye) {
            Some(bytes) => device.write_buffer(&self.buffers[copy], 0, bytes),
            None => Ok(()),
        }
    }

    pub fn buffer(&self, copy: usize) -> &B::Buffer {
        &self.buffers[copy]
    }
}
