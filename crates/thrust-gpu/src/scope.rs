use crate::native::Gpu;
use crate::types::{BlasId, BufferId, ImageId};
use thrust_core::{Error, Result};

#[must_use]
#[derive(Debug, PartialEq, Eq)]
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
        self.set_owner(owner);
        self.scopes.open = Some(Scope {
            owner,
            buffers: Vec::new(),
            images: Vec::new(),
            shapes: Vec::new(),
        });
        Ok(())
    }

    pub fn close_scope(&mut self) -> Result<Scope> {
        self.set_owner(0);
        self.scopes
            .open
            .take()
            .ok_or_else(|| Error::new("gpu.scope", "no scope is open"))
    }

    pub fn release_scope(&mut self, scope: Scope) -> Result<()> {
        self.close_pool()?;
        self.wait_idle()?;
        self.drop_scene();
        for id in scope.shapes {
            self.drop_shape(id);
        }
        for id in scope.buffers {
            self.drop_buffer(id);
        }
        for id in scope.images {
            self.drop_image(id);
        }
        self.release_owner(scope.owner);
        trim(&mut self.buffers);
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
