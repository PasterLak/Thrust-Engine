use crate::archetype::Archetype;
use crate::codecs::{Codecs, ComponentCodec, SavedType, in_type, known, unknown};
use crate::component::{IdSet, Storage};
use crate::entity::{Entity, Place};
use crate::wire::{corrupt, put_text, put_u32, put_u64, take_text, take_u32, take_u64};
use crate::world::World;
use std::sync::atomic::Ordering;
use thrust_core::{Error, Fnv, Result};

const MAGIC: u32 = 0x5453_4e32;

struct NewRow<'a> {
    world: &'a mut World,
    archetype: u32,
    place: Place,
    columns: &'a [usize],
    written: usize,
}

impl NewRow<'_> {
    fn fill(&mut self, types: &[&SavedType<'_>], input: &mut &[u8]) -> Result<()> {
        let (tick, row) = (self.world.tick, self.place.row as usize);
        let base = self.world.chunks.get(self.place.chunk).base.as_ptr();
        for (&index, saved) in self.columns.iter().zip(types) {
            let column = &self.world.archetypes[self.archetype as usize].columns[index];
            unsafe {
                (saved.decoders().value)(input, column.value(base, row))?;
                Archetype::chunk_tick(base, index).store(tick, Ordering::Relaxed);
                if let Some(slot) = column.row_tick(base, row) {
                    slot.write(tick.into());
                }
            }
            self.written += 1;
        }
        Ok(())
    }
}

impl Drop for NewRow<'_> {
    fn drop(&mut self) {
        if self.written == self.columns.len() {
            return;
        }
        let base = self.world.chunks.get(self.place.chunk).base.as_ptr();
        for &index in &self.columns[..self.written] {
            let column = &self.world.archetypes[self.archetype as usize].columns[index];
            if let Some(drop) = column.drop {
                unsafe { drop(column.value(base, self.place.row as usize)) };
            }
        }
        self.world.free_row(self.place);
    }
}

struct Loading<'a> {
    world: &'a mut World,
    complete: bool,
}

impl Drop for Loading<'_> {
    fn drop(&mut self) {
        if !self.complete {
            self.world.clear();
        }
    }
}

impl World {
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.archetypes
            .iter()
            .flat_map(|archetype| archetype.chunks.iter().map(move |&chunk| (archetype, chunk)))
            .flat_map(move |(archetype, chunk)| {
                (0..self.chunks.get(chunk).len).map(move |row| self.entity_in(archetype, chunk, row))
            })
    }

    fn entity_in(&self, archetype: &Archetype, chunk: u32, row: u32) -> Entity {
        let base = self.chunks.get(chunk).base.as_ptr();
        let index = unsafe {
            base.add(archetype.entities as usize)
                .cast::<u32>()
                .add(row as usize)
                .read()
        };
        self.entities.handle(index)
    }

    pub fn unsaved_resources(&self, codecs: &Codecs) -> Vec<&'static str> {
        self.resource_ids
            .iter()
            .filter(|(kind, id)| {
                self.resources[**id as usize].is_some()
                    && !codecs.resources.iter().any(|codec| codec.kind == **kind)
            })
            .map(|(_, &id)| self.resource_names[id as usize])
            .collect()
    }

    fn require_codecs(&self, table: &[Option<&ComponentCodec>]) -> Result<()> {
        let names: Vec<_> = self
            .live_components()
            .iter()
            .filter(|&id| table[id as usize].is_none())
            .map(|id| self.components[id as usize].name)
            .collect();
        if names.is_empty() {
            return Ok(());
        }
        Err(Error::new(
            "ecs.unsaved_component",
            format_args!("register these components first: {}", names.join(", ")),
        ))
    }

    pub fn save(&self, codecs: &Codecs) -> Result<Vec<u8>> {
        let table = codecs.by_component(self);
        self.require_codecs(&table)?;
        let mut out = Vec::new();
        put_u32(&mut out, MAGIC);
        put_u64(&mut out, self.runs);
        self.entities.save(&mut out);
        let used: Vec<_> = table.iter().flatten().collect();
        put_u32(&mut out, used.len() as u32);
        for codec in &used {
            put_text(&mut out, codec.name);
            put_text(&mut out, &codec.layout);
        }
        let mut next = 0;
        let mut places = Vec::with_capacity(table.len());
        for codec in &table {
            places.push(next);
            next += u32::from(codec.is_some());
        }
        let known: Vec<_> = self
            .archetypes
            .iter()
            .filter_map(|archetype| {
                let columns = archetype.columns.iter();
                let codecs = columns.map(|column| table[column.id.0 as usize]);
                Some((archetype, codecs.collect::<Option<Vec<_>>>()?))
            })
            .collect();
        put_u32(&mut out, known.len() as u32);
        for (archetype, codecs) in known {
            put_u32(&mut out, codecs.len() as u32);
            for column in &archetype.columns {
                put_u32(&mut out, places[column.id.0 as usize]);
            }
            put_u32(&mut out, archetype.len as u32);
            for &chunk in &archetype.chunks {
                let base = self.chunks.get(chunk).base.as_ptr();
                for row in 0..self.chunks.get(chunk).len {
                    put_u32(&mut out, self.entity_in(archetype, chunk, row).index());
                    for (column, codec) in archetype.columns.iter().zip(&codecs) {
                        (codec.encode)(unsafe { column.value(base, row as usize) }, &mut out);
                    }
                }
            }
        }
        let sets: Vec<_> = self
            .sparse
            .iter()
            .zip(table.iter().zip(&places))
            .filter_map(|(set, (codec, &place))| Some((set.as_ref()?, (*codec)?, place)))
            .collect();
        put_u32(&mut out, sets.len() as u32);
        for (set, codec, place) in sets {
            put_u32(&mut out, place);
            put_u32(&mut out, set.entities().len() as u32);
            for (slot, &entity) in set.entities().iter().enumerate() {
                put_u32(&mut out, entity);
                (codec.encode)(unsafe { set.value(slot) }, &mut out);
            }
        }
        let count = out.len();
        put_u32(&mut out, 0);
        let mut present = 0u32;
        for codec in &codecs.resources {
            let start = out.len();
            put_text(&mut out, codec.name);
            put_text(&mut out, &codec.layout);
            if (codec.encode)(self, &mut out) {
                present += 1;
            } else {
                out.truncate(start);
            }
        }
        out[count..count + 4].copy_from_slice(&present.to_le_bytes());
        Ok(out)
    }

    pub fn load(&mut self, codecs: &Codecs, bytes: &[u8]) -> Result<()> {
        let mut input = bytes;
        if take_u32(&mut input)? != MAGIC {
            return Err(corrupt("it does not start like a snapshot"));
        }
        let mut loading = Loading {
            world: self,
            complete: false,
        };
        loading.world.read(codecs, &mut input)?;
        if !input.is_empty() {
            return Err(corrupt("it has bytes after its end"));
        }
        loading.complete = true;
        Ok(())
    }

    fn read(&mut self, codecs: &Codecs, input: &mut &[u8]) -> Result<()> {
        self.clear();
        self.runs = take_u64(input)?;
        self.entities.load(input)?;
        let mut types = Vec::new();
        for _ in 0..take_u32(input)? {
            types.push(SavedType::find(codecs, take_text(input)?, take_text(input)?));
        }
        let mut placed = IdSet::default();
        for _ in 0..take_u32(input)? {
            self.read_archetype(&types, input, &mut placed)?;
        }
        if placed.iter().count() != self.entities.len() {
            return Err(corrupt("some entities have no row"));
        }
        for _ in 0..take_u32(input)? {
            self.read_sparse(&types, input)?;
        }
        self.check_families()?;
        for codec in &codecs.resources {
            (codec.remove)(self);
        }
        for _ in 0..take_u32(input)? {
            let name = take_text(input)?;
            let codec = codecs.resources.iter().find(|codec| codec.name == name);
            let codec = codec.ok_or_else(|| unknown(name))?;
            let layout = take_text(input)?;
            if codec.layout == layout {
                (codec.decode)(self, input)?;
            } else {
                (codec.adapt)(layout)
                    .and_then(|decode| decode(self, input))
                    .map_err(|error| in_type(name, &error))?;
            }
        }
        Ok(())
    }

    fn read_archetype(
        &mut self,
        types: &[Result<SavedType<'_>>],
        input: &mut &[u8],
        placed: &mut IdSet,
    ) -> Result<()> {
        let mut row_types = Vec::new();
        for _ in 0..take_u32(input)? {
            row_types.push(known(types, take_u32(input)?)?);
        }
        let ids: Vec<_> = row_types
            .iter()
            .map(|saved| (saved.codec.register)(self))
            .collect();
        if ids
            .iter()
            .any(|id| self.components[id.0 as usize].storage != Storage::Table)
        {
            return Err(corrupt("a component changed its storage"));
        }
        let archetype = self.archetype(ids.clone())?;
        let layout = &self.archetypes[archetype as usize];
        let columns: Vec<_> = ids.iter().filter_map(|&id| layout.column_index(id)).collect();
        if layout.columns.len() != ids.len() {
            return Err(corrupt("an archetype names one component twice"));
        }
        for _ in 0..take_u32(input)? {
            let entity = take_u32(input)?;
            if !self.entities.is_alive(entity) || placed.contains(entity) {
                return Err(corrupt("a row belongs to no entity"));
            }
            placed.insert(entity);
            let place = self.allocate_row(archetype, entity)?;
            NewRow {
                world: self,
                archetype,
                place,
                columns: &columns,
                written: 0,
            }
            .fill(&row_types, input)?;
        }
        Ok(())
    }

    fn read_sparse(&mut self, types: &[Result<SavedType<'_>>], input: &mut &[u8]) -> Result<()> {
        let saved = known(types, take_u32(input)?)?;
        let id = (saved.codec.register)(self);
        let Some(set) = &mut self.sparse[id.0 as usize] else {
            return Err(corrupt("a component changed its storage"));
        };
        for _ in 0..take_u32(input)? {
            let entity = take_u32(input)?;
            if !self.entities.is_alive(entity) {
                return Err(corrupt("a sparse value belongs to no entity"));
            }
            (saved.decoders().sparse)(set, entity, input, self.tick)?;
        }
        Ok(())
    }

    pub fn state_hash(&self, codecs: &Codecs) -> Result<u64> {
        let table = codecs.by_component(self);
        self.require_codecs(&table)?;
        let mut columns: Vec<Vec<_>> = Vec::with_capacity(self.archetypes.len());
        for archetype in &self.archetypes {
            let named = archetype.columns.iter();
            let mut named: Vec<_> = named
                .filter_map(|column| Some((column, table[column.id.0 as usize]?)))
                .collect();
            named.sort_unstable_by_key(|(_, codec)| codec.name);
            columns.push(named);
        }
        let sets = self.sparse.iter().zip(&table);
        let mut sets: Vec<_> = sets
            .filter_map(|(set, codec)| Some((set.as_ref()?, (*codec)?)))
            .collect();
        sets.sort_unstable_by_key(|(_, codec)| codec.name);

        let mut hash = Fnv::default().write(&self.runs.to_le_bytes());
        let mut bytes = Vec::new();
        for entity in self.entities.alive() {
            let place = self.entities.place_of_index(entity.index());
            let chunk = self.chunks.get(place.chunk);
            bytes.clear();
            put_u64(&mut bytes, entity.to_bits());
            for (column, codec) in &columns[chunk.archetype as usize] {
                put_text(&mut bytes, codec.name);
                let value = unsafe { column.value(chunk.base.as_ptr(), place.row as usize) };
                (codec.encode)(value, &mut bytes);
            }
            for (set, codec) in &sets {
                if let Some(slot) = set.find(entity.index()) {
                    put_text(&mut bytes, codec.name);
                    (codec.encode)(unsafe { set.value(slot) }, &mut bytes);
                }
            }
            hash = hash.write(&bytes);
        }
        let mut resources: Vec<_> = codecs.resources.iter().collect();
        resources.sort_unstable_by_key(|codec| codec.name);
        for codec in resources {
            bytes.clear();
            put_text(&mut bytes, codec.name);
            if (codec.encode)(self, &mut bytes) {
                hash = hash.write(&bytes);
            }
        }
        Ok(hash.finish())
    }
}
