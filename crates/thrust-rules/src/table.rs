use crate::Value;

const NONE: u32 = u32::MAX;
const FEWEST: usize = 8;
const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;

fn mixed(sum: u64, value: u64) -> u64 {
    let sum = (sum ^ value).wrapping_mul(SPREAD);
    sum ^ (sum >> 29)
}

fn code(value: Value) -> [u64; 2] {
    match value {
        Value::Name(name) => [1, u64::from(name)],
        Value::Number(number) => [2, number as u64],
        Value::Thing(thing) => [3, thing],
    }
}

fn hash(mask: u32, row: &[Value]) -> usize {
    let columns = row.iter().enumerate();
    let taken = columns.filter(|(column, _)| mask >> column & 1 != 0);
    let sum = taken.fold(SPREAD, |sum, (_, value)| {
        let [kind, bits] = code(*value);
        mixed(mixed(sum, kind), bits)
    });
    (sum >> 32) as usize
}

struct Index {
    mask: u32,
    heads: Vec<u32>,
    next: Vec<u32>,
    before: Vec<u32>,
}

impl Index {
    fn new(mask: u32) -> Self {
        Self {
            mask,
            heads: vec![NONE; FEWEST],
            next: Vec::new(),
            before: Vec::new(),
        }
    }

    fn head(&self, row: &[Value]) -> usize {
        hash(self.mask, row) & (self.heads.len() - 1)
    }

    fn link(&mut self, place: usize, row: &[Value]) {
        let head = self.head(row);
        let next = std::mem::replace(&mut self.heads[head], place as u32);
        if next != NONE {
            self.before[next as usize] = place as u32;
        }
        if place == self.next.len() {
            self.next.push(next);
            self.before.push(NONE);
        } else {
            (self.next[place], self.before[place]) = (next, NONE);
        }
    }

    fn unlink(&mut self, place: usize, row: &[Value]) {
        let (next, before) = (self.next[place], self.before[place]);
        if next != NONE {
            self.before[next as usize] = before;
        }
        if before != NONE {
            self.next[before as usize] = next;
        } else {
            let head = self.head(row);
            self.heads[head] = next;
        }
    }

    fn fill(&mut self, values: &[Value], width: usize, count: usize) {
        let heads = self.heads.len().max((count + 1).next_power_of_two());
        self.heads.clear();
        self.heads.resize(heads, NONE);
        self.next.clear();
        self.before.clear();
        for place in 0..count {
            self.link(place, &values[place * width..][..width]);
        }
    }
}

pub(crate) struct Table {
    width: usize,
    count: usize,
    values: Vec<Value>,
    pub rounds: Vec<u32>,
    indices: Vec<Index>,
}

impl Table {
    pub fn new(width: usize) -> Self {
        Self {
            width,
            count: 0,
            values: Vec::new(),
            rounds: Vec::new(),
            indices: vec![Index::new((1 << width) - 1)],
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn row(&self, place: usize) -> &[Value] {
        &self.values[place * self.width..][..self.width]
    }

    pub fn index(&mut self, mask: u32) -> usize {
        if let Some(found) = self.indices.iter().position(|index| index.mask == mask) {
            return found;
        }
        let mut index = Index::new(mask);
        index.fill(&self.values, self.width, self.count);
        self.indices.push(index);
        self.indices.len() - 1
    }

    pub fn index_of(&self, mask: u32) -> Option<usize> {
        self.indices.iter().position(|index| index.mask == mask)
    }

    pub fn matching(&self, index: usize, probe: &[Value]) -> impl Iterator<Item = usize> + use<'_> {
        let index = &self.indices[index];
        let head = Some(index.heads[index.head(probe)]).filter(|head| *head != NONE);
        let after = |place: &u32| Some(index.next[*place as usize]).filter(|next| *next != NONE);
        std::iter::successors(head, after).map(|place| place as usize)
    }

    pub fn find(&self, row: &[Value]) -> Option<usize> {
        self.matching(0, row).find(|place| self.row(*place) == row)
    }

    pub fn add(&mut self, row: &[Value], round: u32) -> bool {
        if self.find(row).is_some() {
            return false;
        }
        self.values.extend_from_slice(row);
        self.rounds.push(round);
        for index in &mut self.indices {
            if self.count == index.heads.len() {
                index.fill(&self.values, self.width, self.count);
            }
            index.link(self.count, row);
        }
        self.count += 1;
        true
    }

    pub fn remove(&mut self, place: usize) {
        let (width, last) = (self.width, self.count - 1);
        for index in &mut self.indices {
            index.unlink(place, &self.values[place * width..][..width]);
        }
        if place != last {
            for index in &mut self.indices {
                index.unlink(last, &self.values[last * width..][..width]);
            }
            self.values.copy_within(last * width.., place * width);
            self.rounds[place] = self.rounds[last];
        }
        self.values.truncate(last * width);
        self.rounds.truncate(last);
        self.count = last;
        for index in &mut self.indices {
            index.next.truncate(last);
            index.before.truncate(last);
            if place != last {
                index.link(place, &self.values[place * width..][..width]);
            }
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.values.clear();
        self.rounds.clear();
        for index in &mut self.indices {
            index.heads.fill(NONE);
            index.next.clear();
            index.before.clear();
        }
    }

    pub fn bytes(&self) -> usize {
        let linked = self
            .indices
            .iter()
            .map(|index| (index.heads.capacity() + index.next.capacity() + index.before.capacity()) * 4);
        self.values.capacity() * size_of::<Value>() + self.rounds.capacity() * 4 + linked.sum::<usize>()
    }

    pub fn holds_the_same(&self, other: &Self) -> bool {
        self.count == other.count && (0..self.count).all(|place| other.find(self.row(place)).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::Random;

    #[test]
    fn a_table_agrees_with_a_plain_list() {
        let mut random = Random::new(5);
        let mut table = Table::new(2);
        let first = table.index(1);
        let mut list: Vec<[Value; 2]> = Vec::new();
        for _ in 0..4000 {
            let mut pick = || Value::Number((random.unit() * 12.0) as i64);
            let row = [pick(), pick()];
            let known = list.iter().position(|other| *other == row);
            assert_eq!(table.find(&row).is_some(), known.is_some());
            match known {
                Some(place) => {
                    list.swap_remove(place);
                    table.remove(table.find(&row).unwrap());
                }
                None => {
                    list.push(row);
                    assert!(table.add(&row, 0));
                }
            }
            let probe = [pick(), Value::Number(0)];
            let found = table.matching(first, &probe);
            let found = found.filter(|place| table.row(*place)[0] == probe[0]).count();
            assert_eq!(found, list.iter().filter(|other| other[0] == probe[0]).count());
            assert_eq!(table.len(), list.len());
        }
    }
}
