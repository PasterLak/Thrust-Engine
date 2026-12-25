use crate::accel::BlasId;
use crate::device::Gpu;
use crate::resources::{BufferId, Image, ImageId};
use thrust_core::Result;

#[derive(Default)]
pub struct Group {
    pub(crate) buffers: Vec<BufferId>,
    pub(crate) images: Vec<ImageId>,
    pub(crate) accels: Vec<BlasId>,
}

impl Gpu {
    pub fn open_group(&mut self) {
        self.group = Some(Group::default());
        self.memory.grouped = true;
    }

    pub fn close_group(&mut self) -> Group {
        self.memory.grouped = false;
        self.group.take().unwrap_or_default()
    }

    pub fn release_group(&mut self, group: Group) -> Result<()> {
        self.wait_idle()?;
        self.flush_retired();
        let (context, memory) = (&self.context, &mut self.memory);
        if !group.accels.is_empty()
            && let Some((accel, rebuild)) = self.tlas.take()
        {
            accel.destroy(context, memory);
            rebuild.destroy(context, memory);
        }
        for id in group.accels {
            if let Some((accel, refit)) = self.accels[id.0 as usize].take() {
                accel.destroy(context, memory);
                if let Some(refit) = refit {
                    refit.destroy(context, memory);
                }
            }
        }
        while self.accels.last().is_some_and(Option::is_none) {
            self.accels.pop();
        }
        for id in group.buffers {
            if let Some(buffer) = self.buffers[id.0 as usize].take() {
                buffer.destroy(context, memory);
                self.free_buffers.push(id);
            }
        }
        for id in group.images {
            let vacant = Image::vacant(self.images[id.0 as usize].desc);
            let image = std::mem::replace(&mut self.images[id.0 as usize], vacant);
            image.destroy(context);
            if let Some(slice) = image.owned {
                memory.release(context, slice);
            }
            self.free_images.push(id);
        }
        Ok(())
    }
}
