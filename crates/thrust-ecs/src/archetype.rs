use crate::chunk::CHUNK_BYTES;
use crate::component::{ComponentId, ComponentInfo, DropValue, IdSet, MAX_ALIGN};
use std::sync::atomic::{AtomicU64, Ordering};
use thrust_core::{Error, Result};

const TICK_BYTES: usize = size_of::<AtomicU64>();

#[derive(Clone, Copy)]
pub(crate) struct Column {
    pub id: ComponentId,
    pub values: u32,
    pub size: u32,
    pub ticks: Option<u32>,
    pub drop: Option<DropValue>,
}

pub(crate) struct Archetype {
    pub columns: Box<[Column]>,
    pub members: IdSet,
    pub entities: u32,
    pub capacity: u32,
    pub chunks: Vec<u32>,
    pub len: usize,
}

fn place(cursor: &mut usize, bytes: usize) -> u32 {
    let start = cursor.next_multiple_of(MAX_ALIGN);
    *cursor = start + bytes;
    start as u32
}

impl Archetype {
    pub fn new(components: &[(ComponentId, ComponentInfo)]) -> Result<Self> {
        let row_bytes = |info: &ComponentInfo| info.size + if info.track_each { TICK_BYTES } else { 0 };
        let row: usize = size_of::<u32>() + components.iter().map(|(_, info)| row_bytes(info)).sum::<usize>();
        let mut members = IdSet::default();
        components.iter().for_each(|(id, _)| members.insert(id.0));
        for capacity in (1..=CHUNK_BYTES / row).rev() {
            let mut end = components.len() * TICK_BYTES;
            let entities = end.next_multiple_of(size_of::<u32>());
            end = entities + capacity * size_of::<u32>();
            let columns = components
                .iter()
                .map(|(id, info)| Column {
                    id: *id,
                    values: if info.size == 0 {
                        0
                    } else {
                        place(&mut end, capacity * info.size)
                    },
                    size: info.size as u32,
                    ticks: info.track_each.then(|| place(&mut end, capacity * TICK_BYTES)),
                    drop: info.drop,
                })
                .collect();
            if end <= CHUNK_BYTES {
                return Ok(Self {
                    columns,
                    members,
                    entities: entities as u32,
                    capacity: capacity as u32,
                    chunks: Vec::new(),
                    len: 0,
                });
            }
        }
        Err(Error::new(
            "ecs.row_too_large",
            format_args!("one entity needs {row} bytes and a chunk holds {CHUNK_BYTES}"),
        ))
    }

    pub fn column_index(&self, id: ComponentId) -> Option<usize> {
        self.columns.iter().position(|column| column.id == id)
    }

    pub unsafe fn chunk_tick<'a>(base: *mut u8, column: usize) -> &'a AtomicU64 {
        unsafe { &*base.cast::<AtomicU64>().add(column) }
    }

    pub unsafe fn raise_tick(base: *mut u8, column: usize, tick: u64) {
        let slot = unsafe { Self::chunk_tick(base, column) };
        slot.store(slot.load(Ordering::Relaxed).max(tick), Ordering::Relaxed);
    }
}

impl Column {
    pub unsafe fn value(&self, base: *mut u8, row: usize) -> *mut u8 {
        unsafe { base.add(self.values as usize + row * self.size as usize) }
    }

    pub unsafe fn row_tick(&self, base: *mut u8, row: usize) -> Option<*mut AtomicU64> {
        self.ticks
            .map(|ticks| unsafe { base.add(ticks as usize).cast::<AtomicU64>().add(row) })
    }

    pub unsafe fn copy_row(&self, from: (*mut u8, usize), target: &Self, to: (*mut u8, usize)) {
        unsafe {
            target
                .value(to.0, to.1)
                .copy_from_nonoverlapping(self.value(from.0, from.1), self.size as usize);
            if let (Some(source), Some(target)) = (self.row_tick(from.0, from.1), target.row_tick(to.0, to.1))
            {
                target.copy_from_nonoverlapping(source, 1);
            }
        }
    }
}
