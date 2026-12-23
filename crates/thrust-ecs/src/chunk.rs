use crate::component::MAX_ALIGN;
use crate::entity::Place;
use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::ptr::NonNull;
use thrust_core::{Error, Result};

pub(crate) const CHUNK_BYTES: usize = 16 * 1024;
const SPARE_LIMIT: usize = 64;

const LAYOUT: Layout = match Layout::from_size_align(CHUNK_BYTES, MAX_ALIGN) {
    Ok(layout) => layout,
    Err(_) => panic!("chunk layout"),
};

#[derive(Clone, Copy)]
pub(crate) struct Chunk {
    pub base: NonNull<u8>,
    pub archetype: u32,
    pub len: u32,
}

pub(crate) struct Chunks {
    slots: Vec<Chunk>,
    vacant: Vec<u32>,
    spare: Vec<NonNull<u8>>,
    limit: u32,
    allocated: usize,
    peak: usize,
}

impl Chunks {
    pub fn new(limit: u32) -> Self {
        Self {
            slots: Vec::new(),
            vacant: Vec::new(),
            spare: Vec::new(),
            limit: limit.min(Place::MAX_CHUNKS),
            allocated: 0,
            peak: 0,
        }
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn bytes(&self) -> usize {
        self.allocated * CHUNK_BYTES
    }

    pub fn peak_bytes(&self) -> usize {
        self.peak * CHUNK_BYTES
    }

    pub fn get(&self, id: u32) -> &Chunk {
        &self.slots[id as usize]
    }

    pub fn get_mut(&mut self, id: u32) -> &mut Chunk {
        &mut self.slots[id as usize]
    }

    pub fn acquire(&mut self, archetype: u32) -> Result<u32> {
        if self.vacant.is_empty() && self.slots.len() >= self.limit as usize {
            return Err(Error::new(
                "ecs.chunk_limit",
                format_args!("the world holds at most {} chunks", self.limit),
            ));
        }
        let base = self.spare.pop().unwrap_or_else(|| {
            self.allocated += 1;
            self.peak = self.peak.max(self.allocated);
            NonNull::new(unsafe { alloc(LAYOUT) }).unwrap_or_else(|| handle_alloc_error(LAYOUT))
        });
        let chunk = Chunk {
            base,
            archetype,
            len: 0,
        };
        Ok(if let Some(id) = self.vacant.pop() {
            self.slots[id as usize] = chunk;
            id
        } else {
            self.slots.push(chunk);
            self.slots.len() as u32 - 1
        })
    }

    pub fn release(&mut self, id: u32) {
        let base = std::mem::replace(&mut self.slots[id as usize].base, NonNull::dangling());
        self.vacant.push(id);
        if self.spare.len() < SPARE_LIMIT {
            self.spare.push(base);
        } else {
            self.allocated -= 1;
            unsafe { dealloc(base.as_ptr(), LAYOUT) };
        }
    }
}

impl Drop for Chunks {
    fn drop(&mut self) {
        for &id in &self.vacant {
            self.slots[id as usize].len = u32::MAX;
        }
        let used = self.slots.iter().filter(|chunk| chunk.len != u32::MAX);
        for base in used.map(|chunk| chunk.base).chain(self.spare.iter().copied()) {
            unsafe { dealloc(base.as_ptr(), LAYOUT) };
        }
    }
}
