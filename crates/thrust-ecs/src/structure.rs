use crate::archetype::Archetype;
use crate::bundle::{Bundle, BundleSink};
use crate::component::{Component, ComponentId, Storage};
use crate::entity::{Entity, Place};
use crate::family::Family;
use crate::world::World;
use std::any::{TypeId, type_name};
use std::sync::atomic::Ordering;
use thrust_core::{Error, Result};

pub(crate) struct BundleInfo {
    ids: Box<[ComponentId]>,
    spawn: u32,
}

#[derive(Clone)]
pub(crate) struct Transition {
    target: u32,
    ids: Box<[ComponentId]>,
    columns: Box<[Option<u16>]>,
    replaces: Box<[bool]>,
}

struct RowWriter<'a> {
    world: &'a mut World,
    transition: u32,
    entity: u32,
    base: *mut u8,
    row: usize,
    next: usize,
}

impl BundleSink for RowWriter<'_> {
    #[inline]
    fn put<T: Component>(&mut self, value: T) {
        let index = self.next;
        self.next += 1;
        let world = &mut *self.world;
        let transition = &world.transitions[self.transition as usize];
        let Some(slot) = transition.columns[index].map(usize::from) else {
            if let Some(set) = &mut world.sparse[transition.ids[index].0 as usize] {
                unsafe { set.insert(self.entity, value, world.tick) };
            }
            return;
        };
        let column = &world.archetypes[transition.target as usize].columns[slot];
        unsafe {
            let target = column.value(self.base, self.row).cast::<T>();
            if std::mem::needs_drop::<T>()
                && transition.replaces[index]
                && let Some(drop) = column.drop
            {
                drop(target.cast());
            }
            target.write(value);
            Archetype::chunk_tick(self.base, slot).store(world.tick, Ordering::Relaxed);
            if let Some(tick) = column.row_tick(self.base, self.row) {
                tick.write(world.tick.into());
            }
        }
    }
}

fn dead(entity: Entity) -> Error {
    Error::new(
        "ecs.dead_entity",
        format_args!("entity {entity:?} does not exist"),
    )
}

impl World {
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Result<Entity> {
        let info = self.bundle::<B>()?;
        self.spawn_as(info, bundle)
    }

    pub fn spawn_batch<B: Bundle>(&mut self, bundles: impl IntoIterator<Item = B>) -> Result<()> {
        let info = self.bundle::<B>()?;
        let bundles = bundles.into_iter();
        self.entities.reserve(bundles.size_hint().0);
        for bundle in bundles {
            self.spawn_as(info, bundle)?;
        }
        Ok(())
    }

    #[inline]
    fn spawn_as<B: Bundle>(&mut self, info: u32, bundle: B) -> Result<Entity> {
        let transition = self.bundles[info as usize].spawn;
        let target = self.transitions[transition as usize].target;
        let entity = self.entities.allocate()?;
        let place = match self.allocate_row(target, entity.index()) {
            Ok(place) => place,
            Err(error) => {
                self.entities.release(entity);
                return Err(error);
            }
        };
        self.write_bundle(bundle, transition, entity, place);
        Ok(entity)
    }

    #[inline]
    fn write_bundle<B: Bundle>(&mut self, bundle: B, transition: u32, entity: Entity, place: Place) {
        let base = self.chunks.get(place.chunk).base.as_ptr();
        bundle.write(&mut RowWriter {
            world: self,
            transition,
            entity: entity.index(),
            base,
            row: place.row as usize,
            next: 0,
        });
    }

    pub fn insert<B: Bundle>(&mut self, entity: Entity, bundle: B) -> Result<()> {
        let mut place = self.entities.place(entity).ok_or_else(|| dead(entity))?;
        let info = self.bundle::<B>()?;
        let source = self.chunks.get(place.chunk).archetype;
        let transition = match self.insert_edges.get(&(source, info)) {
            Some(&transition) => transition,
            None => {
                let transition = self.insertion(Some(source), info)?;
                self.insert_edges.insert((source, info), transition);
                transition
            }
        };
        let target = self.transitions[transition as usize].target;
        if target != source {
            place = self.move_row(entity.index(), place, target)?;
        }
        self.write_bundle(bundle, transition, entity, place);
        Ok(())
    }

    pub fn remove<B: Bundle>(&mut self, entity: Entity) -> Result<()> {
        let place = self.entities.place(entity).ok_or_else(|| dead(entity))?;
        let info = self.bundle::<B>()?;
        let source = self.chunks.get(place.chunk).archetype;
        let target = match self.remove_edges.get(&(source, info)) {
            Some(&target) => target,
            None => {
                let ids = &self.bundles[info as usize].ids;
                let columns = &self.archetypes[source as usize].columns;
                let kept: Vec<_> = columns
                    .iter()
                    .map(|column| column.id)
                    .filter(|id| !ids.contains(id))
                    .collect();
                let target = self.archetype(kept)?;
                self.remove_edges.insert((source, info), target);
                target
            }
        };
        if target != source {
            self.move_row(entity.index(), place, target)?;
        }
        for id in &self.bundles[info as usize].ids {
            if let Some(set) = &mut self.sparse[id.0 as usize] {
                set.remove(entity.index());
            }
        }
        Ok(())
    }

    pub fn despawn(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        if self.get::<Family>(entity).is_some() {
            self.unlink(entity);
        }
        let mut doomed = std::mem::take(&mut self.doomed);
        doomed.push(entity);
        while let Some(entity) = doomed.pop() {
            doomed.extend(self.children(entity));
            if let Some(place) = self.entities.place(entity) {
                self.despawn_one(entity, place);
            }
        }
        self.doomed = doomed;
        true
    }

    fn despawn_one(&mut self, entity: Entity, place: Place) {
        for set in self.sparse.iter_mut().flatten() {
            set.remove(entity.index());
        }
        let chunk = self.chunks.get(place.chunk);
        for column in &self.archetypes[chunk.archetype as usize].columns {
            if let Some(drop) = column.drop {
                unsafe { drop(column.value(chunk.base.as_ptr(), place.row as usize)) };
            }
        }
        self.free_row(place);
        self.entities.release(entity);
    }

    fn bundle<B: Bundle>(&mut self) -> Result<u32> {
        if let Some(&info) = self.bundle_ids.get(&TypeId::of::<B>()) {
            return Ok(info);
        }
        let mut ids = Vec::new();
        B::ids(self, &mut ids);
        if (1..ids.len()).any(|index| ids[..index].contains(&ids[index])) {
            return Err(Error::new(
                "ecs.duplicate_component",
                format_args!("{} holds one component twice", type_name::<B>()),
            ));
        }
        let info = self.bundles.len() as u32;
        self.bundles.push(BundleInfo {
            ids: ids.into(),
            spawn: 0,
        });
        match self.insertion(None, info) {
            Ok(spawn) => self.bundles[info as usize].spawn = spawn,
            Err(error) => {
                self.bundles.pop();
                return Err(error);
            }
        }
        self.bundle_ids.insert(TypeId::of::<B>(), info);
        Ok(info)
    }

    fn insertion(&mut self, source: Option<u32>, info: u32) -> Result<u32> {
        let ids = self.bundles[info as usize].ids.clone();
        let mut table: Vec<_> = source
            .iter()
            .flat_map(|&source| self.archetypes[source as usize].columns.iter())
            .map(|column| column.id)
            .collect();
        let replaces = ids.iter().map(|id| table.contains(id)).collect();
        let in_table = |id: &ComponentId| self.components[id.0 as usize].storage == Storage::Table;
        table.extend(ids.iter().copied().filter(in_table));
        let target = self.archetype(table)?;
        let columns = &self.archetypes[target as usize];
        self.transitions.push(Transition {
            target,
            columns: ids
                .iter()
                .map(|&id| columns.column_index(id).map(|index| index as u16))
                .collect(),
            ids,
            replaces,
        });
        Ok(self.transitions.len() as u32 - 1)
    }

    pub(crate) fn archetype(&mut self, mut ids: Vec<ComponentId>) -> Result<u32> {
        ids.sort_unstable();
        ids.dedup();
        if let Some(&id) = self.archetype_ids.get(ids.as_slice()) {
            return Ok(id);
        }
        let components: Vec<_> = ids
            .iter()
            .map(|&id| (id, self.components[id.0 as usize]))
            .collect();
        self.archetypes.push(Archetype::new(&components)?);
        let id = self.archetypes.len() as u32 - 1;
        self.archetype_ids.insert(ids.into(), id);
        Ok(id)
    }

    pub(crate) fn allocate_row(&mut self, archetype_id: u32, entity: u32) -> Result<Place> {
        let archetype = &mut self.archetypes[archetype_id as usize];
        let open = archetype.chunks.last().copied();
        let id = match open.filter(|&id| self.chunks.get(id).len < archetype.capacity) {
            Some(id) => id,
            None => {
                let id = self.chunks.acquire(archetype_id)?;
                archetype.chunks.push(id);
                let base = self.chunks.get(id).base.as_ptr().cast::<u64>();
                for column in 0..archetype.columns.len() {
                    unsafe { base.add(column).write(0) };
                }
                id
            }
        };
        let chunk = self.chunks.get_mut(id);
        let place = Place {
            chunk: id,
            row: chunk.len,
        };
        chunk.len += 1;
        archetype.len += 1;
        unsafe {
            let entities = chunk.base.add(archetype.entities as usize).cast::<u32>();
            entities.add(place.row as usize).write(entity);
        }
        self.entities.set_place(entity, place);
        Ok(place)
    }

    fn move_row(&mut self, entity: u32, from: Place, target: u32) -> Result<Place> {
        let to = self.allocate_row(target, entity)?;
        let source = self.chunks.get(from.chunk);
        let (old, new) = (source.base.as_ptr(), self.chunks.get(to.chunk).base.as_ptr());
        let target = &self.archetypes[target as usize];
        for (index, column) in self.archetypes[source.archetype as usize]
            .columns
            .iter()
            .enumerate()
        {
            unsafe {
                if let Some(slot) = target.column_index(column.id) {
                    column.copy_row(
                        (old, from.row as usize),
                        &target.columns[slot],
                        (new, to.row as usize),
                    );
                    let tick = Archetype::chunk_tick(old, index).load(Ordering::Relaxed);
                    Archetype::raise_tick(new, slot, tick);
                } else if let Some(drop) = column.drop {
                    drop(column.value(old, from.row as usize));
                }
            }
        }
        self.free_row(from);
        Ok(to)
    }

    pub(crate) fn free_row(&mut self, hole: Place) {
        let archetype = &mut self.archetypes[self.chunks.get(hole.chunk).archetype as usize];
        let Some(&last_id) = archetype.chunks.last() else {
            return;
        };
        let target = self.chunks.get(hole.chunk).base.as_ptr();
        let last = self.chunks.get_mut(last_id);
        last.len -= 1;
        archetype.len -= 1;
        let row = last.len;
        let source = last.base.as_ptr();
        if (last_id, row) != (hole.chunk, hole.row) {
            unsafe {
                for (index, column) in archetype.columns.iter().enumerate() {
                    column.copy_row((source, row as usize), column, (target, hole.row as usize));
                    if last_id != hole.chunk {
                        let tick = Archetype::chunk_tick(source, index).load(Ordering::Relaxed);
                        Archetype::raise_tick(target, index, tick);
                    }
                }
                let offset = archetype.entities as usize;
                let moved = source.add(offset).cast::<u32>().add(row as usize).read();
                let slot = target.add(offset).cast::<u32>().add(hole.row as usize);
                slot.write(moved);
                self.entities.set_place(moved, hole);
            }
        }
        if row == 0 {
            archetype.chunks.pop();
            self.chunks.release(last_id);
        }
    }
}
