use crate::accel::BlasId;
use crate::device::Gpu;
use crate::resources::{BufferId, Image, ImageId};
use thrust_core::{Error, Result};

#[must_use]
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Scope {
    owner: u32,
    buffers: Vec<BufferId>,
    images: Vec<ImageId>,
    shapes: Vec<BlasId>,
}

#[derive(Default)]
pub(crate) struct Scopes {
    open: Option<Scope>,
    opened: u32,
}

impl Scopes {
    pub fn note_buffer(&mut self, id: BufferId) {
        if let Some(scope) = &mut self.open {
            scope.buffers.push(id);
        }
    }

    pub fn note_image(&mut self, id: ImageId) {
        if let Some(scope) = &mut self.open {
            scope.images.push(id);
        }
    }

    pub fn note_shape(&mut self, id: BlasId) {
        if let Some(scope) = &mut self.open {
            scope.shapes.push(id);
        }
    }
}

fn trim<T>(slots: &mut Vec<Option<T>>) {
    let kept = slots.iter().rposition(Option::is_some).map_or(0, |last| last + 1);
    slots.truncate(kept);
}

impl Gpu {
    pub fn open_scope(&mut self) -> Result<()> {
        if self.scopes.open.is_some() {
            return Err(Error::new("gpu.scope", "a scope is already open"));
        }
        self.scopes.opened += 1;
        let owner = self.scopes.opened;
        self.memory.owner = owner;
        self.scopes.open = Some(Scope {
            owner,
            buffers: Vec::new(),
            images: Vec::new(),
            shapes: Vec::new(),
        });
        Ok(())
    }

    pub fn close_scope(&mut self) -> Result<Scope> {
        self.memory.owner = 0;
        self.scopes
            .open
            .take()
            .ok_or_else(|| Error::new("gpu.scope", "no scope is open"))
    }

    pub fn scoped<T>(&mut self, make: impl FnOnce(&mut Self) -> Result<T>) -> Result<(T, Scope)> {
        self.open_scope()?;
        let made = make(self);
        let scope = self.close_scope()?;
        match made {
            Ok(made) => Ok((made, scope)),
            Err(error) => {
                self.release_scope(scope)?;
                Err(error)
            }
        }
    }

    pub fn release_scope(&mut self, scope: Scope) -> Result<()> {
        if self
            .pool
            .as_ref()
            .is_some_and(|pool| scope.buffers.contains(&pool.geometry()))
        {
            self.close_pool()?;
        }
        self.wait_idle()?;
        self.flush_retired();
        let (context, memory) = (&self.context, &mut self.memory);
        if !scope.shapes.is_empty()
            && let Some((accel, rebuild)) = self.tlas.take()
        {
            accel.destroy(context, memory);
            rebuild.destroy(context, memory);
        }
        for id in scope.shapes {
            if let Some((accel, refit)) = self.accels[id.0 as usize].take() {
                accel.destroy(context, memory);
                if let Some(refit) = refit {
                    refit.destroy(context, memory);
                }
            }
        }
        for id in scope.buffers {
            if let Some(buffer) = self.buffers[id.0 as usize].take() {
                buffer.destroy(context, memory);
            }
            self.free_buffers.push(id);
        }
        for id in scope.images {
            let vacant = Image::vacant(self.images[id.0 as usize].desc);
            let image = std::mem::replace(&mut self.images[id.0 as usize], vacant);
            image.destroy(context);
            if let Some(slice) = image.owned {
                memory.release(context, slice);
            }
            self.stream.free_slot(id);
        }
        memory.release_owner(context, scope.owner);
        trim(&mut self.accels);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::trim;

    #[test]
    fn only_empty_slots_at_the_end_are_dropped() {
        let mut slots = vec![None, Some(1), None, None];
        trim(&mut slots);
        assert_eq!(slots, [None, Some(1)]);
        let mut empty: Vec<Option<u8>> = vec![None, None];
        trim(&mut empty);
        assert!(empty.is_empty());
    }
}
