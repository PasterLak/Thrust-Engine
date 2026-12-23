use crate::component::{ComponentInfo, DropValue};
use std::alloc::{Layout, alloc, dealloc, handle_alloc_error, realloc};
use std::num::NonZeroUsize;
use std::ptr::NonNull;
use std::sync::atomic::AtomicU64;

const PAGE: usize = 1024;
const NONE: u32 = u32::MAX;
const FIRST_CAPACITY: usize = 8;

pub(crate) struct SparseSet {
    pages: Vec<Option<Box<[u32; PAGE]>>>,
    entities: Vec<u32>,
    values: NonNull<u8>,
    capacity: usize,
    size: usize,
    align: usize,
    drop: Option<DropValue>,
    ticks: Option<Vec<AtomicU64>>,
    pub tick: AtomicU64,
}

impl SparseSet {
    pub fn new(info: &ComponentInfo) -> Self {
        Self {
            pages: Vec::new(),
            entities: Vec::new(),
            values: NonNull::without_provenance(NonZeroUsize::new(info.align).unwrap_or(NonZeroUsize::MIN)),
            capacity: 0,
            size: info.size,
            align: info.align,
            drop: info.drop,
            ticks: info.track_each.then(Vec::new),
            tick: AtomicU64::new(0),
        }
    }

    pub fn bytes(&self) -> usize {
        self.pages.iter().flatten().count() * size_of::<[u32; PAGE]>()
            + self.pages.capacity() * size_of::<usize>()
            + self.entities.capacity() * size_of::<u32>()
            + self.capacity * self.size
            + self
                .ticks
                .as_ref()
                .map_or(0, |ticks| ticks.capacity() * size_of::<u64>())
    }

    pub fn entities(&self) -> &[u32] {
        &self.entities
    }

    pub fn values(&self) -> *mut u8 {
        self.values.as_ptr()
    }

    pub fn row_ticks(&self) -> Option<&[AtomicU64]> {
        self.ticks.as_deref()
    }

    pub fn find(&self, entity: u32) -> Option<usize> {
        let page = self.pages.get(entity as usize / PAGE)?.as_ref()?;
        let slot = page[entity as usize % PAGE];
        (slot != NONE).then_some(slot as usize)
    }

    fn slot_mut(&mut self, entity: u32) -> &mut u32 {
        let page = entity as usize / PAGE;
        if page >= self.pages.len() {
            self.pages.resize_with(page + 1, || None);
        }
        &mut self.pages[page].get_or_insert_with(|| Box::new([NONE; PAGE]))[entity as usize % PAGE]
    }

    fn layout(&self, capacity: usize) -> Layout {
        self.size
            .checked_mul(capacity)
            .and_then(|bytes| Layout::from_size_align(bytes, self.align).ok())
            .unwrap_or_else(|| handle_alloc_error(Layout::new::<u8>()))
    }

    fn grow(&mut self) {
        let capacity = (self.capacity * 2).max(FIRST_CAPACITY);
        if self.size > 0 {
            let layout = self.layout(capacity);
            let values = unsafe {
                if self.capacity == 0 {
                    alloc(layout)
                } else {
                    realloc(self.values(), self.layout(self.capacity), layout.size())
                }
            };
            self.values = NonNull::new(values).unwrap_or_else(|| handle_alloc_error(layout));
        }
        self.capacity = capacity;
    }

    pub unsafe fn value(&self, slot: usize) -> *mut u8 {
        unsafe { self.values().add(slot * self.size) }
    }

    pub unsafe fn insert<T>(&mut self, entity: u32, value: T, tick: u64) {
        *self.tick.get_mut() = tick;
        if let Some(slot) = self.find(entity) {
            unsafe {
                if let Some(drop) = self.drop {
                    drop(self.value(slot));
                }
                self.value(slot).cast::<T>().write(value);
            }
            if let Some(ticks) = &mut self.ticks {
                *ticks[slot].get_mut() = tick;
            }
            return;
        }
        let slot = self.entities.len();
        if slot == self.capacity {
            self.grow();
        }
        *self.slot_mut(entity) = slot as u32;
        self.entities.push(entity);
        if let Some(ticks) = &mut self.ticks {
            ticks.push(AtomicU64::new(tick));
        }
        unsafe { self.value(slot).cast::<T>().write(value) };
    }

    pub fn clear(&mut self) {
        if let Some(drop) = self.drop {
            (0..self.entities.len()).for_each(|slot| unsafe { drop(self.value(slot)) });
        }
        for entity in std::mem::take(&mut self.entities) {
            *self.slot_mut(entity) = NONE;
        }
        if let Some(ticks) = &mut self.ticks {
            ticks.clear();
        }
    }

    pub fn remove(&mut self, entity: u32) -> bool {
        let Some(slot) = self.find(entity) else {
            return false;
        };
        let last = self.entities.len() - 1;
        unsafe {
            if let Some(drop) = self.drop {
                drop(self.value(slot));
            }
            if slot != last {
                self.value(slot)
                    .copy_from_nonoverlapping(self.value(last), self.size);
            }
        }
        *self.slot_mut(self.entities[last]) = slot as u32;
        *self.slot_mut(entity) = NONE;
        self.entities.swap_remove(slot);
        if let Some(ticks) = &mut self.ticks {
            ticks.swap_remove(slot);
        }
        true
    }
}

impl Drop for SparseSet {
    fn drop(&mut self) {
        unsafe {
            if let Some(drop) = self.drop {
                (0..self.entities.len()).for_each(|slot| drop(self.value(slot)));
            }
            if self.capacity > 0 && self.size > 0 {
                dealloc(self.values(), self.layout(self.capacity));
            }
        }
    }
}
