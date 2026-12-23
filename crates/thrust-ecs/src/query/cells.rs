use crate::archetype::Archetype;
use crate::component::{Component, ComponentId, Storage};
use crate::sparse::SparseSet;
use crate::world::World;
use std::ops::{Deref, DerefMut};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy)]
pub struct ChunkView<'w> {
    pub(crate) world: &'w World,
    pub(crate) archetype: &'w Archetype,
    pub(crate) base: *mut u8,
    pub(crate) tick: u64,
    pub(crate) last_run: u64,
}

impl ChunkView<'_> {
    pub(crate) unsafe fn entities(&self) -> *const u32 {
        unsafe { self.base.add(self.archetype.entities as usize).cast() }
    }
}

pub struct Cells<'w, T> {
    pub(crate) values: *mut T,
    pub(crate) block: &'w AtomicU64,
    pub(crate) tick: u64,
    row_ticks: *const AtomicU64,
    set: Option<&'w SparseSet>,
    entities: *const u32,
}

impl<T> Clone for Cells<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Cells<'_, T> {}

impl<'w, T: Component> Cells<'w, T> {
    pub(crate) unsafe fn open(view: ChunkView<'w>, id: ComponentId) -> Option<Self> {
        let entities = unsafe { view.entities() };
        if T::STORAGE == Storage::Sparse {
            let set = view.world.sparse[id.0 as usize].as_ref()?;
            return Some(Self {
                values: set.values().cast(),
                block: &set.tick,
                tick: view.tick,
                row_ticks: set.row_ticks().map_or(ptr::null(), <[AtomicU64]>::as_ptr),
                set: Some(set),
                entities,
            });
        }
        let index = view.archetype.column_index(id)?;
        let column = &view.archetype.columns[index];
        unsafe {
            Some(Self {
                values: column.value(view.base, 0).cast(),
                block: Archetype::chunk_tick(view.base, index),
                tick: view.tick,
                row_ticks: column
                    .row_tick(view.base, 0)
                    .map_or(ptr::null(), |ticks| ticks.cast_const()),
                set: None,
                entities,
            })
        }
    }

    pub(crate) fn mark_block(&self) {
        self.block.store(self.tick, Ordering::Relaxed);
    }

    #[inline(always)]
    pub(crate) unsafe fn slot(&self, row: usize) -> Option<usize> {
        match self.set {
            Some(set) if T::STORAGE == Storage::Sparse => set.find(unsafe { *self.entities.add(row) }),
            _ => Some(row),
        }
    }

    #[inline(always)]
    pub(crate) unsafe fn row_tick(&self, slot: usize) -> Option<&'w AtomicU64> {
        T::TRACK_EACH.then(|| unsafe { &*self.row_ticks.add(slot) })
    }
}

pub struct Mut<'w, T> {
    value: &'w mut T,
    block: &'w AtomicU64,
    row: Option<&'w AtomicU64>,
    tick: u64,
}

impl<'w, T> Mut<'w, T> {
    pub(crate) fn new(value: &'w mut T, block: &'w AtomicU64, row: Option<&'w AtomicU64>, tick: u64) -> Self {
        Self {
            value,
            block,
            row,
            tick,
        }
    }
}

impl<T> Deref for Mut<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for Mut<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        self.block.store(self.tick, Ordering::Relaxed);
        if let Some(row) = self.row {
            row.store(self.tick, Ordering::Relaxed);
        }
        self.value
    }
}
