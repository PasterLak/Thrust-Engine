use super::cells::ChunkView;
use crate::component::IdSet;
use crate::sparse::SparseSet;
use crate::world::World;
use std::ops::Range;

pub(crate) struct Spans<'w> {
    pub world: &'w World,
    pub matched: &'w [u32],
    pub members: &'w IdSet,
    pub driver: Option<&'w SparseSet>,
    pub tick: u64,
    pub last_run: u64,
    pub next: usize,
    pub remaining: usize,
}

impl<'w> Spans<'w> {
    fn view(&self, chunk: u32) -> ChunkView<'w> {
        let chunk = self.world.chunks.get(chunk);
        ChunkView {
            world: self.world,
            archetype: &self.world.archetypes[chunk.archetype as usize],
            base: chunk.base.as_ptr(),
            tick: self.tick,
            last_run: self.last_run,
        }
    }

    fn next_driven(&mut self, set: &SparseSet) -> Option<(ChunkView<'w>, Range<usize>)> {
        while self.remaining > 0 {
            let place = self.world.entities.place_of_index(set.entities()[self.next]);
            self.next += 1;
            self.remaining -= 1;
            if self
                .members
                .contains(self.world.chunks.get(place.chunk).archetype)
            {
                let row = place.row as usize;
                return Some((self.view(place.chunk), row..row + 1));
            }
        }
        None
    }
}

impl<'w> Iterator for Spans<'w> {
    type Item = (ChunkView<'w>, Range<usize>);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(set) = self.driver {
            return self.next_driven(set);
        }
        while self.remaining > 0 {
            let (&id, rest) = self.matched.split_first()?;
            let archetype = &self.world.archetypes[id as usize];
            if self.next >= archetype.len {
                self.next -= archetype.len;
                self.matched = rest;
                continue;
            }
            let capacity = archetype.capacity as usize;
            let (chunk, row) = (self.next / capacity, self.next % capacity);
            let count = (capacity - row)
                .min(archetype.len - self.next)
                .min(self.remaining);
            self.next += count;
            self.remaining -= count;
            return Some((self.view(archetype.chunks[chunk]), row..row + count));
        }
        None
    }
}
