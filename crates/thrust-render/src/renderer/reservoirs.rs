use super::Renderer;
use thrust_core::Result;
use thrust_gpu::{BufferId, BufferKind, Gpu};

const RECORD: u64 = 24;
const HEADROOM: u64 = 5;

pub(super) struct Reservoirs {
    pub buffers: [BufferId; 2],
    pub fresh: bool,
    capacity: u64,
}

impl Reservoirs {
    pub fn addresses(&self, gpu: &Gpu, now: usize) -> Result<[u64; 2]> {
        let previous = if self.fresh {
            0
        } else {
            gpu.address(self.buffers[now ^ 1])?
        };
        Ok([gpu.address(self.buffers[now])?, previous])
    }
}

impl Renderer {
    pub(super) fn prepare_reservoirs(&mut self, gpu: &mut Gpu) -> Result<()> {
        let count = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height);
        let needed = count(self.internal_size());
        let wanted = self.settings.resampling;
        let enough = self
            .reservoirs
            .as_ref()
            .is_some_and(|reservoirs| reservoirs.capacity >= needed);
        if wanted && enough {
            return Ok(());
        }
        if let Some(old) = self.reservoirs.take() {
            for buffer in old.buffers {
                gpu.release_buffer(buffer)?;
            }
        }
        if wanted {
            let capacity = (needed * HEADROOM / 4).min(count(self.output));
            self.reservoirs = Some(Reservoirs {
                buffers: [
                    gpu.create_buffer(capacity * RECORD, BufferKind::Device)?,
                    gpu.create_buffer(capacity * RECORD, BufferKind::Device)?,
                ],
                fresh: true,
                capacity,
            });
        }
        Ok(())
    }
}
