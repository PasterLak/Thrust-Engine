use std::fmt;
use std::num::NonZeroU32;
use thrust_core::{Error, Result};

const NONE: u32 = u32::MAX;
const ROW_BITS: u32 = 12;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entity {
    index: u32,
    generation: NonZeroU32,
}

impl Entity {
    pub fn index(self) -> u32 {
        self.index
    }

    pub fn to_bits(self) -> u64 {
        u64::from(self.generation.get()) << 32 | u64::from(self.index)
    }

    pub fn from_bits(bits: u64) -> Option<Self> {
        let generation = NonZeroU32::new((bits >> 32) as u32)?;
        (generation.get() % 2 == 1).then_some(Self {
            index: bits as u32,
            generation,
        })
    }
}

impl fmt::Debug for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}v{}", self.index, self.generation.get() / 2)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Place {
    pub chunk: u32,
    pub row: u32,
}

impl Place {
    pub const MAX_CHUNKS: u32 = 1 << (32 - ROW_BITS);

    fn pack(self) -> u32 {
        self.chunk << ROW_BITS | self.row
    }

    fn unpack(bits: u32) -> Self {
        Self {
            chunk: bits >> ROW_BITS,
            row: bits & ((1 << ROW_BITS) - 1),
        }
    }
}

struct Record {
    generation: u32,
    place: u32,
}

pub(crate) struct Entities {
    records: Vec<Record>,
    free: u32,
    alive: u32,
    limit: u32,
}

impl Entities {
    pub fn new(limit: u32) -> Self {
        Self {
            records: Vec::new(),
            free: NONE,
            alive: 0,
            limit,
        }
    }

    pub fn len(&self) -> usize {
        self.alive as usize
    }

    pub fn bytes(&self) -> usize {
        self.records.capacity() * size_of::<Record>()
    }

    pub fn reserve(&mut self, extra: usize) {
        let room = self.limit as usize - self.records.len();
        self.records.reserve(extra.min(room));
    }

    pub fn allocate(&mut self) -> Result<Entity> {
        let index = if self.free == NONE {
            let index = self.records.len() as u32;
            if index >= self.limit {
                return Err(Error::new(
                    "ecs.entity_limit",
                    format_args!("the world holds at most {} entities", self.limit),
                ));
            }
            self.records.push(Record {
                generation: 0,
                place: 0,
            });
            index
        } else {
            let index = self.free;
            self.free = self.records[index as usize].place;
            index
        };
        let record = &mut self.records[index as usize];
        record.generation += 1;
        self.alive += 1;
        Ok(self.handle(index))
    }

    pub fn release(&mut self, entity: Entity) {
        let record = &mut self.records[entity.index as usize];
        record.generation = record.generation.wrapping_add(1);
        self.alive -= 1;
        if record.generation != 0 {
            record.place = self.free;
            self.free = entity.index;
        }
    }

    pub fn handle(&self, index: u32) -> Entity {
        let generation = self.records[index as usize].generation;
        Entity {
            index,
            generation: NonZeroU32::new(generation).unwrap_or(NonZeroU32::MIN),
        }
    }

    pub fn place(&self, entity: Entity) -> Option<Place> {
        let record = self.records.get(entity.index as usize)?;
        (record.generation == entity.generation.get()).then(|| Place::unpack(record.place))
    }

    pub fn place_of_index(&self, index: u32) -> Place {
        Place::unpack(self.records[index as usize].place)
    }

    pub fn set_place(&mut self, index: u32, place: Place) {
        self.records[index as usize].place = place.pack();
    }
}
