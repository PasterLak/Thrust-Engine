use crate::component::IdSet;
use crate::wire::{corrupt, put_u32, take_u32};
use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;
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

impl FromStr for Entity {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let parse = || {
            let (index, reuse) = text.split_once('v')?;
            let generation = reuse.parse::<u32>().ok()?.checked_mul(2)?.checked_add(1)?;
            Some(Self {
                index: index.parse().ok()?,
                generation: NonZeroU32::new(generation)?,
            })
        };
        parse().ok_or_else(|| {
            Error::new(
                "ecs.bad_entity",
                format_args!("{text} is not an entity, which looks like 12v0"),
            )
        })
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

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.free = NONE;
        self.alive = 0;
    }

    pub fn is_alive(&self, index: u32) -> bool {
        let record = self.records.get(index as usize);
        record.is_some_and(|record| record.generation % 2 == 1)
    }

    pub fn alive(&self) -> impl Iterator<Item = Entity> + '_ {
        (0..self.records.len() as u32)
            .filter(|&index| self.is_alive(index))
            .map(|index| self.handle(index))
    }

    pub fn save(&self, out: &mut Vec<u8>) {
        put_u32(out, self.records.len() as u32);
        self.records
            .iter()
            .for_each(|record| put_u32(out, record.generation));
        let free = || {
            let first = (self.free != NONE).then_some(self.free);
            std::iter::successors(first, |&index| {
                let next = self.records[index as usize].place;
                (next != NONE).then_some(next)
            })
        };
        put_u32(out, free().count() as u32);
        free().for_each(|index| put_u32(out, index));
    }

    pub fn load(&mut self, input: &mut &[u8]) -> Result<()> {
        self.clear();
        let count = take_u32(input)?;
        if count > self.limit {
            return Err(Error::new(
                "ecs.entity_limit",
                format_args!(
                    "the snapshot needs {count} entities, the world holds {}",
                    self.limit
                ),
            ));
        }
        for _ in 0..count {
            let generation = take_u32(input)?;
            self.alive += generation % 2;
            self.records.push(Record { generation, place: 0 });
        }
        let mut seen = IdSet::default();
        let mut previous = NONE;
        for _ in 0..take_u32(input)? {
            let index = take_u32(input)?;
            let known = index < count && !self.is_alive(index) && !seen.contains(index);
            if !known {
                return Err(corrupt("its list of free entities is wrong"));
            }
            seen.insert(index);
            if previous == NONE {
                self.free = index;
            } else {
                self.records[previous as usize].place = index;
            }
            self.records[index as usize].place = NONE;
            previous = index;
        }
        Ok(())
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
