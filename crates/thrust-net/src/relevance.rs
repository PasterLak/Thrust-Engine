use crate::{MOST_RECORD_BYTES, Shot};

const HEAD: usize = 4;
const NEWCOMER: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct RelevanceDesc {
    pub players: u8,
    pub bytes: usize,
}

impl Default for RelevanceDesc {
    fn default() -> Self {
        Self {
            players: 16,
            bytes: 900,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Need {
    pub id: u32,
    pub urgency: f32,
}

impl Need {
    pub const ALWAYS: f32 = f32::INFINITY;

    pub fn by_distance(id: u32, distance: f32, near: f32, reach: f32) -> Self {
        let urgency = if distance > reach {
            0.0
        } else {
            (near / distance.max(near)).powi(2)
        };
        Self { id, urgency }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    id: u32,
    debt: f32,
    kind: u8,
    present: bool,
    start: u32,
    count: u32,
}

#[derive(Default)]
struct Memory {
    held: Vec<Held>,
    bytes: Vec<u8>,
}

impl Memory {
    fn of(&self, held: &Held) -> &[u8] {
        &self.bytes[held.start as usize..][..held.count as usize]
    }
}

pub struct Relevance {
    budget: usize,
    players: Vec<Memory>,
    next: Memory,
    needs: Vec<Need>,
    order: Vec<u32>,
    one: Vec<u8>,
}

fn cost(old: Option<&[u8]>, new: &[u8]) -> usize {
    let Some(old) = old.filter(|old| old.len() == new.len()) else {
        return HEAD + 2 + new.len();
    };
    let changed = old.iter().zip(new).filter(|(old, new)| old != new).count();
    if changed == 0 {
        0
    } else {
        HEAD + new.len().div_ceil(8) + changed
    }
}

impl Relevance {
    pub fn new(desc: RelevanceDesc) -> Self {
        Self {
            budget: desc.bytes,
            players: (0..desc.players).map(|_| Memory::default()).collect(),
            next: Memory::default(),
            needs: Vec::new(),
            order: Vec::new(),
            one: Vec::with_capacity(MOST_RECORD_BYTES),
        }
    }

    pub fn forget(&mut self, player: u8) {
        if let Some(memory) = self.players.get_mut(usize::from(player)) {
            memory.held.clear();
            memory.bytes.clear();
        }
    }

    pub fn show(
        &mut self,
        player: u8,
        shot: &mut Shot,
        needs: impl IntoIterator<Item = Need>,
        mut write: impl FnMut(u32, &mut Vec<u8>) -> u8,
    ) {
        let Some(memory) = self.players.get_mut(usize::from(player)) else {
            return;
        };
        self.needs.clear();
        self.needs
            .extend(needs.into_iter().filter(|need| need.urgency > 0.0));
        if !self.needs.is_sorted_by_key(|need| need.id) {
            self.needs.sort_unstable_by_key(|need| need.id);
        }
        self.needs.dedup_by_key(|need| need.id);
        let next = &mut self.next;
        next.held.clear();
        next.bytes.clear();
        let mut old = memory.held.iter().peekable();
        for need in &self.needs {
            while old.next_if(|held| held.id < need.id).is_some() {}
            let held = old.next_if(|held| held.id == need.id).copied();
            let mut held = held.unwrap_or(Held {
                id: need.id,
                debt: need.urgency * NEWCOMER,
                ..Held::default()
            });
            held.debt += need.urgency;
            next.held.push(held);
        }
        self.order.clear();
        self.order.extend(0..next.held.len() as u32);
        let debt = |slot: &u32| next.held[*slot as usize].debt;
        self.order
            .sort_unstable_by(|one, other| debt(other).total_cmp(&debt(one)).then(one.cmp(other)));
        let (mut spent, mut done) = (0, 0);
        for slot in &self.order {
            let held = &mut next.held[*slot as usize];
            if spent >= self.budget && held.debt.is_finite() {
                break;
            }
            self.one.clear();
            let kind = write(held.id, &mut self.one);
            self.one.truncate(MOST_RECORD_BYTES);
            let before = (held.present && held.kind == kind).then(|| memory.of(held));
            let price = cost(before, &self.one);
            if spent > 0 && spent + price > self.budget && held.debt.is_finite() {
                break;
            }
            spent += price;
            done += 1;
            *held = Held {
                id: held.id,
                debt: 0.0,
                kind,
                present: true,
                start: next.bytes.len() as u32,
                count: self.one.len() as u32,
            };
            next.bytes.extend_from_slice(&self.one);
        }
        for slot in &self.order[done..] {
            let held = &mut next.held[*slot as usize];
            let start = next.bytes.len() as u32;
            next.bytes.extend_from_slice(memory.of(held));
            held.start = start;
        }
        for held in next.held.iter().filter(|held| held.present) {
            shot.put(held.id, held.kind, next.of(held));
        }
        std::mem::swap(memory, next);
    }
}
