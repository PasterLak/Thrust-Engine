use crate::archetype::Archetype;
use crate::chunk::Chunks;
use crate::component::{Component, ComponentId, ComponentInfo, IdMap, Storage, TypeMap};
use crate::entity::{Entities, Entity, Place};
use crate::query::{Mut, QueryData, QueryFilter, QueryState};
use crate::resource::{ResMut, Resource, ResourceCell};
use crate::sparse::SparseSet;
use crate::structure::{BundleInfo, Transition};
use std::any::{TypeId, type_name};
use std::sync::atomic::{AtomicU64, Ordering};
use thrust_core::{MemoryKind, MemoryReport, Result};

static NEXT_WORLD: AtomicU64 = AtomicU64::new(1);

fn next_world() -> u64 {
    let module = (&raw const NEXT_WORLD).addr() as u64;
    module << 16 ^ NEXT_WORLD.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
pub struct WorldLimits {
    pub entities: u32,
    pub chunks: u32,
    pub seed: u64,
}

impl Default for WorldLimits {
    fn default() -> Self {
        Self {
            entities: 1 << 22,
            chunks: 1 << 16,
            seed: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldMemory {
    pub chunk_bytes: usize,
    pub chunk_peak_bytes: usize,
    pub entity_bytes: usize,
    pub sparse_bytes: usize,
}

pub struct World {
    pub(crate) id: u64,
    pub(crate) seed: u64,
    pub(crate) tick: u64,
    pub(crate) runs: u64,
    pub(crate) entities: Entities,
    pub(crate) chunks: Chunks,
    pub(crate) components: Vec<ComponentInfo>,
    pub(crate) component_ids: TypeMap<ComponentId>,
    pub(crate) archetypes: Vec<Archetype>,
    pub(crate) archetype_ids: std::collections::HashMap<Box<[ComponentId]>, u32>,
    pub(crate) bundles: Vec<BundleInfo>,
    pub(crate) bundle_ids: TypeMap<u32>,
    pub(crate) transitions: Vec<Transition>,
    pub(crate) insert_edges: IdMap<(u32, u32), u32>,
    pub(crate) remove_edges: IdMap<(u32, u32), u32>,
    pub(crate) sparse: Vec<Option<SparseSet>>,
    pub(crate) resources: Vec<Option<ResourceCell>>,
    pub(crate) resource_names: Vec<&'static str>,
    pub(crate) resource_ids: TypeMap<u32>,
    pub(crate) doomed: Vec<Entity>,
}

unsafe impl Send for World {}
unsafe impl Sync for World {}

impl Default for World {
    fn default() -> Self {
        Self::new(WorldLimits::default())
    }
}

impl World {
    pub fn new(limits: WorldLimits) -> Self {
        Self {
            id: next_world(),
            seed: limits.seed,
            tick: 1,
            runs: 0,
            entities: Entities::new(limits.entities),
            chunks: Chunks::new(limits.chunks),
            components: Vec::new(),
            component_ids: TypeMap::default(),
            archetypes: Vec::new(),
            archetype_ids: Default::default(),
            bundles: Vec::new(),
            bundle_ids: TypeMap::default(),
            transitions: Vec::new(),
            insert_edges: IdMap::default(),
            remove_edges: IdMap::default(),
            sparse: Vec::new(),
            resources: Vec::new(),
            resource_names: Vec::new(),
            resource_ids: TypeMap::default(),
            doomed: Vec::new(),
        }
    }

    pub fn limits(&self) -> WorldLimits {
        WorldLimits {
            entities: self.entities.limit(),
            chunks: self.chunks.limit(),
            seed: self.seed,
        }
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.place(entity).is_some()
    }

    pub fn memory(&self) -> WorldMemory {
        WorldMemory {
            chunk_bytes: self.chunks.bytes(),
            chunk_peak_bytes: self.chunks.peak_bytes(),
            entity_bytes: self.entities.bytes(),
            sparse_bytes: self.sparse.iter().flatten().map(SparseSet::bytes).sum(),
        }
    }

    pub fn report(&self, report: &mut MemoryReport) {
        let memory = self.memory();
        let bytes = memory.chunk_bytes + memory.entity_bytes + memory.sparse_bytes;
        report.add("world", MemoryKind::Ram, bytes);
    }

    pub(crate) fn component<T: Component>(&mut self) -> ComponentId {
        *self.component_ids.entry(TypeId::of::<T>()).or_insert_with(|| {
            let info = ComponentInfo::of::<T>();
            self.sparse
                .push((info.storage == Storage::Sparse).then(|| SparseSet::new(&info)));
            self.components.push(info);
            ComponentId(self.components.len() as u32 - 1)
        })
    }

    fn slot<T: Component>(&self, entity: Entity) -> Option<(*mut T, &AtomicU64, Option<&AtomicU64>)> {
        let Place { chunk, row } = self.entities.place(entity)?;
        let id = *self.component_ids.get(&TypeId::of::<T>())?;
        if T::STORAGE == Storage::Sparse {
            let set = self.sparse[id.0 as usize].as_ref()?;
            let slot = set.find(entity.index())?;
            let value = unsafe { set.values().cast::<T>().add(slot) };
            return Some((value, &set.tick, set.row_ticks().map(|ticks| &ticks[slot])));
        }
        let chunk = self.chunks.get(chunk);
        let archetype = &self.archetypes[chunk.archetype as usize];
        let index = archetype.column_index(id)?;
        let (column, base) = (&archetype.columns[index], chunk.base.as_ptr());
        unsafe {
            Some((
                column.value(base, row as usize).cast(),
                Archetype::chunk_tick(base, index),
                column.row_tick(base, row as usize).map(|tick| &*tick),
            ))
        }
    }

    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        self.slot::<T>(entity).map(|(value, ..)| unsafe { &*value })
    }

    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<Mut<'_, T>> {
        let tick = self.tick;
        self.slot::<T>(entity)
            .map(|(value, block, row)| Mut::new(unsafe { &mut *value }, block, row, tick))
    }

    pub fn query<D: QueryData, F: QueryFilter>(&mut self) -> Result<QueryState<D, F>> {
        QueryState::new(self)
    }

    pub(crate) fn resource_id<T: Resource>(&mut self) -> u32 {
        *self.resource_ids.entry(TypeId::of::<T>()).or_insert_with(|| {
            self.resources.push(None);
            self.resource_names.push(type_name::<T>());
            self.resources.len() as u32 - 1
        })
    }

    pub fn insert_resource<T: Resource>(&mut self, value: T) {
        let id = self.resource_id::<T>();
        self.resources[id as usize] = Some(ResourceCell::new(value, self.tick));
    }

    fn resource_cell<T: Resource>(&self) -> Option<&ResourceCell> {
        let id = *self.resource_ids.get(&TypeId::of::<T>())?;
        self.resources[id as usize].as_ref()
    }

    pub fn resource<T: Resource>(&self) -> Option<&T> {
        self.resource_cell::<T>()
            .map(|cell| unsafe { cell.value.cast::<T>().as_ref() })
    }

    pub fn resource_mut<T: Resource>(&mut self) -> Option<ResMut<'_, T>> {
        let tick = self.tick;
        self.resource_cell::<T>().map(|cell| ResMut {
            value: unsafe { cell.value.cast::<T>().as_mut() },
            slot: &cell.tick,
            tick,
            changed: false,
        })
    }

    pub fn remove_resource<T: Resource>(&mut self) -> Option<T> {
        let id = *self.resource_ids.get(&TypeId::of::<T>())?;
        self.resources[id as usize]
            .take()
            .map(|cell| unsafe { cell.take::<T>() })
    }
}

impl World {
    pub(crate) fn clear(&mut self) {
        self.drop_values();
        for archetype in &mut self.archetypes {
            archetype.len = 0;
            for id in archetype.chunks.drain(..) {
                self.chunks.release(id);
            }
        }
        self.sparse.iter_mut().flatten().for_each(SparseSet::clear);
        self.entities.clear();
    }

    fn drop_values(&mut self) {
        for archetype in &self.archetypes {
            for column in &archetype.columns {
                let Some(drop) = column.drop else {
                    continue;
                };
                for &id in &archetype.chunks {
                    let chunk = self.chunks.get(id);
                    for row in 0..chunk.len as usize {
                        unsafe { drop(column.value(chunk.base.as_ptr(), row)) };
                    }
                }
            }
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.drop_values();
    }
}
