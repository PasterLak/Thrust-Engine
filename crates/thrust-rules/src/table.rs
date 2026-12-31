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

fn hash(mask: u32, row: &[Value]) -> u32 {
    let columns = row.iter().enumerate();
    let taken = columns.filter(|(column, _)| mask >> column & 1 != 0);
    let sum = taken.fold(SPREAD, |sum, (_, value)| {
        let [kind, bits] = code(*value);
        mixed(mixed(sum, kind), bits)
    });
    (sum >> 32) as u32
}

struct Index {
    mask: u32,
    heads: Vec<u32>,
    next: Vec<u32>,
    before: Vec<u32>,
    codes: Vec<u32>,
}

impl Index {
    fn new(mask: u32) -> Self {
        Self {
            mask,
            heads: vec![NONE; FEWEST],
            next: Vec::new(),
            before: Vec::new(),
            codes: Vec::new(),
        }
    }

    fn head(&self, code: u32) -> usize {
        code as usize & (self.heads.len() - 1)
    }

    fn link(&mut self, place: usize, code: u32) {
        let head = self.head(code);
        let next = std::mem::replace(&mut self.heads[head], place as u32);
        if next != NONE {
            self.before[next as usize] = place as u32;
        }
        if place == self.next.len() {
            self.next.push(next);
            self.before.push(NONE);
            self.codes.push(code);
        } else {
            (self.next[place], self.before[place], self.codes[place]) = (next, NONE, code);
        }
    }

    fn unlink(&mut self, place: usize) {
        let (next, before) = (self.next[place], self.before[place]);
        if next != NONE {
            self.before[next as usize] = before;
        }
        if before != NONE {
            self.next[before as usize] = next;
        } else {
            let head = self.head(self.codes[place]);
            self.heads[head] = next;
        }
    }

    fn fill(&mut self, values: &[Value], width: usize, count: usize) {
        self.codes.clear();
        self.next.clear();
        self.before.clear();
        for place in 0..count {
            self.codes
                .push(hash(self.mask, &values[place * width..][..width]));
        }
        self.next.resize(count, NONE);
        self.before.resize(count, NONE);
        self.widen(count);
    }

    fn widen(&mut self, count: usize) {
        let heads = self.heads.len().max((count + 1).next_power_of_two());
        self.heads.clear();
        self.heads.resize(heads, NONE);
        for place in 0..count {
            self.link(place, self.codes[place]);
        }
    }

    fn matching(&self, code: u32) -> impl Iterator<Item = usize> + use<'_> {
        let head = Some(self.heads[self.head(code)]).filter(|head| *head != NONE);
        let after = |place: &u32| Some(self.next[*place as usize]).filter(|next| *next != NONE);
        std::iter::successors(head, after)
            .map(|place| place as usize)
            .filter(move |place| self.codes[*place] == code)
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
        if let Some(found) = self.index_of(mask) {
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
        index.matching(hash(index.mask, probe))
    }

    pub fn code(&self, row: &[Value]) -> u32 {
        hash(self.indices[0].mask, row)
    }

    pub fn find(&self, row: &[Value]) -> Option<usize> {
        self.find_coded(row, self.code(row))
    }

    pub fn find_coded(&self, row: &[Value], code: u32) -> Option<usize> {
        self.indices[0]
            .matching(code)
            .find(|place| self.row(*place) == row)
    }

    pub fn add(&mut self, row: &[Value], round: u32) -> bool {
        self.add_coded(row, self.code(row), round)
    }

    pub fn add_coded(&mut self, row: &[Value], code: u32, round: u32) -> bool {
        if self.find_coded(row, code).is_some() {
            return false;
        }
        self.values.extend_from_slice(row);
        self.rounds.push(round);
        for (number, index) in self.indices.iter_mut().enumerate() {
            if self.count == index.heads.len() {
                index.widen(self.count);
            }
            let code = if number == 0 { code } else { hash(index.mask, row) };
            index.link(self.count, code);
        }
        self.count += 1;
        true
    }

    pub fn remove(&mut self, place: usize) {
        let (width, last) = (self.width, self.count - 1);
        if place != last {
            self.values.copy_within(last * width.., place * width);
            self.rounds[place] = self.rounds[last];
        }
        self.values.truncate(last * width);
        self.rounds.truncate(last);
        self.count = last;
        for index in &mut self.indices {
            let code = index.codes[last];
            index.unlink(place);
            if place != last {
                index.unlink(last);
                index.link(place, code);
            }
            index.next.truncate(last);
            index.before.truncate(last);
            index.codes.truncate(last);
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
            index.codes.clear();
        }
    }

    pub fn bytes(&self) -> usize {
        let linked = self
            .indices
            .iter()
            .map(|index| [&index.heads, &index.next, &index.before, &index.codes])
            .map(|lists| lists.map(|list| list.capacity() * 4).iter().sum::<usize>());
        self.values.capacity() * size_of::<Value>() + self.rounds.capacity() * 4 + linked.sum::<usize>()
    }

    pub fn reserve(&mut self, count: usize) {
        let more = count.saturating_sub(self.count);
        self.values.reserve(more * self.width);
        self.rounds.reserve(more);
        for index in &mut self.indices {
            for list in [&mut index.next, &mut index.before, &mut index.codes] {
                list.reserve(more);
            }
            if index.heads.len() < count {
                index.heads.resize(count.next_power_of_two(), NONE);
                index.widen(self.count);
            }
        }
    }

    pub fn code_at(&self, place: usize) -> u32 {
        self.indices[0].codes[place]
    }

    pub fn is_copy_of(&self, other: &Self) -> bool {
        self.count == other.count && self.values == other.values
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
