use std::any::{TypeId, type_name};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

pub(crate) const MAX_ALIGN: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Storage {
    Table,
    Sparse,
}

pub trait Component: Send + Sync + 'static {
    const STORAGE: Storage = Storage::Table;
    const TRACK_EACH: bool = false;
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ComponentId(pub(crate) u32);

pub(crate) type DropValue = unsafe extern "C" fn(*mut u8);

unsafe extern "C" fn drop_value<T>(value: *mut u8) {
    unsafe { value.cast::<T>().drop_in_place() };
}

pub(crate) const fn drop_of<T>() -> Option<DropValue> {
    if std::mem::needs_drop::<T>() {
        Some(drop_value::<T>)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ComponentInfo {
    pub name: &'static str,
    pub size: usize,
    pub align: usize,
    pub drop: Option<DropValue>,
    pub storage: Storage,
    pub track_each: bool,
}

impl ComponentInfo {
    pub fn of<T: Component>() -> Self {
        const {
            assert!(
                align_of::<T>() <= MAX_ALIGN,
                "components align to 64 bytes at most"
            )
        };
        Self {
            name: type_name::<T>(),
            size: size_of::<T>(),
            align: align_of::<T>(),
            drop: drop_of::<T>(),
            storage: T::STORAGE,
            track_each: T::TRACK_EACH,
        }
    }
}

#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(23) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

pub(crate) type IdMap<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;
pub(crate) type TypeMap<V> = IdMap<TypeId, V>;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct IdSet(Vec<u64>);

impl IdSet {
    pub fn insert(&mut self, id: u32) {
        let word = id as usize / 64;
        if word >= self.0.len() {
            self.0.resize(word + 1, 0);
        }
        self.0[word] |= 1 << (id % 64);
    }

    pub fn contains(&self, id: u32) -> bool {
        let word = self.0.get(id as usize / 64).copied().unwrap_or(0);
        word >> (id % 64) & 1 == 1
    }

    pub fn union(&mut self, other: &Self) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (word, other) in self.0.iter_mut().zip(&other.0) {
            *word |= other;
        }
    }

    pub fn first_common(&self, other: &Self) -> Option<u32> {
        self.0
            .iter()
            .zip(&other.0)
            .enumerate()
            .find(|(_, (a, b))| *a & *b != 0)
            .map(|(index, (a, b))| index as u32 * 64 + (a & b).trailing_zeros())
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.first_common(other).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.0.len() as u32 * 64).filter(|&id| self.contains(id))
    }
}
