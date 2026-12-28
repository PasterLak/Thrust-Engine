use thrust_core::Result;
use thrust_gpu::{BufferId, BufferKind, Gpu};

pub(crate) const COPIES: usize = 2;

#[derive(Clone, Copy)]
pub(crate) struct Turns([BufferId; COPIES]);

impl Turns {
    pub fn new(gpu: &mut Gpu, bytes: u64, kind: BufferKind) -> Result<Self> {
        Ok(Self([
            gpu.create_buffer(bytes, kind)?,
            gpu.create_buffer(bytes, kind)?,
        ]))
    }

    pub fn each(&self) -> [BufferId; COPIES] {
        self.0
    }

    pub fn now(&self, gpu: &Gpu) -> BufferId {
        self.0[gpu.frame_slot()]
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.now(gpu))
    }

    pub fn release(self, gpu: &mut Gpu) -> Result<()> {
        self.0
            .into_iter()
            .try_for_each(|buffer| gpu.release_buffer(buffer))
    }
}
