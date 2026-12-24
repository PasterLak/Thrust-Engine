use std::ops::Range;
use thrust_gpu::{Usage, UsageSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Access {
    pub node: u16,
    pub usage: Usage,
    pub writes: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct Structure {
    pub ends: Vec<u32>,
    pub accesses: Vec<Access>,
    pub transients: Vec<Option<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Level {
    pub steps: Range<u32>,
    pub fresh: Range<u32>,
    pub before: UsageSet,
    pub after: UsageSet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub transient: u8,
    pub first: u16,
    pub last: u16,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub structure: Structure,
    pub steps: Vec<u16>,
    pub levels: Vec<Level>,
    pub fresh: Vec<u16>,
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Default)]
struct State {
    written: UsageSet,
    readers: UsageSet,
    readable: UsageSet,
    writable: UsageSet,
    written_at: Option<u16>,
}

impl Structure {
    pub fn clear(&mut self) {
        self.ends.clear();
        self.accesses.clear();
        self.transients.clear();
    }

    pub fn accesses_of(&self, pass: usize) -> &[Access] {
        let start = if pass == 0 { 0 } else { self.ends[pass - 1] };
        &self.accesses[start as usize..self.ends[pass] as usize]
    }

    fn is_transient(&self, access: &Access) -> bool {
        self.transients[access.node as usize].is_some()
    }

    fn live(&self) -> Vec<bool> {
        let mut live = vec![false; self.ends.len()];
        let mut needed = vec![false; self.transients.len()];
        for pass in (0..self.ends.len()).rev() {
            let accesses = self.accesses_of(pass);
            live[pass] = accesses
                .iter()
                .any(|access| access.writes && (!self.is_transient(access) || needed[access.node as usize]));
            if live[pass] {
                for access in accesses.iter().filter(|access| !access.writes) {
                    needed[access.node as usize] = true;
                }
            }
        }
        live
    }

    fn levels(&self, live: &[bool]) -> Result<Vec<u16>, usize> {
        let mut written = vec![0u16; self.transients.len()];
        let mut touched = written.clone();
        let mut levels = vec![0u16; self.ends.len()];
        for pass in (0..self.ends.len()).filter(|pass| live[*pass]) {
            let accesses = self.accesses_of(pass);
            let mut level = 0;
            for access in accesses {
                let node = access.node as usize;
                if !access.writes && self.is_transient(access) && written[node] == 0 {
                    return Err(pass);
                }
                level = level.max(if access.writes {
                    touched[node]
                } else {
                    written[node]
                });
            }
            levels[pass] = level;
            for access in accesses {
                let node = access.node as usize;
                touched[node] = touched[node].max(level + 1);
                if access.writes {
                    written[node] = level + 1;
                }
            }
        }
        Ok(levels)
    }
}

impl State {
    fn wants(&self, access: &Access) -> UsageSet {
        let usage = UsageSet::of(access.usage);
        if access.writes {
            let earlier = self.written.with(self.readers);
            if self.writable.holds(usage) {
                UsageSet::NONE
            } else {
                earlier
            }
        } else if self.readable.holds(usage) {
            UsageSet::NONE
        } else {
            self.written
        }
    }

    fn pass_barrier(&mut self, before: UsageSet, after: UsageSet) {
        if before.holds(self.written) {
            self.readable = self.readable.with(after);
            if before.holds(self.readers) {
                self.writable = self.writable.with(after);
            }
        }
    }

    fn apply(&mut self, access: &Access, level: u16) {
        let usage = UsageSet::of(access.usage);
        if !access.writes {
            self.readers = self.readers.with(usage);
            self.writable = UsageSet::NONE;
        } else if self.written_at == Some(level) {
            self.written = self.written.with(usage);
        } else {
            *self = Self {
                written: usage,
                written_at: Some(level),
                ..Self::default()
            };
        }
    }
}

impl Plan {
    pub fn compile(structure: &Structure) -> Result<Self, usize> {
        let live = structure.live();
        let levels = structure.levels(&live)?;
        let mut steps: Vec<u16> = (0..structure.ends.len() as u16)
            .filter(|pass| live[*pass as usize])
            .collect();
        steps.sort_by_key(|pass| levels[*pass as usize]);
        let mut plan = Self {
            structure: structure.clone(),
            steps,
            levels: Vec::new(),
            fresh: Vec::new(),
            spans: Vec::new(),
        };
        let mut states = vec![State::default(); structure.transients.len()];
        let mut reused = UsageSet::NONE;
        let mut start = 0;
        while start < plan.steps.len() {
            let level = levels[plan.steps[start] as usize];
            let count = plan.steps[start..]
                .iter()
                .take_while(|pass| levels[**pass as usize] == level)
                .count();
            plan.add_level(start..start + count, &mut states, &mut reused);
            start += count;
        }
        Ok(plan)
    }

    fn add_level(&mut self, steps: Range<usize>, states: &mut [State], reused: &mut UsageSet) {
        let index = self.levels.len() as u16;
        let first_fresh = self.fresh.len() as u32;
        let (mut before, mut after) = (UsageSet::NONE, UsageSet::NONE);
        let accesses = || {
            self.steps[steps.clone()]
                .iter()
                .flat_map(|pass| self.structure.accesses_of(*pass as usize))
        };
        for access in accesses() {
            let wanted = states[access.node as usize].wants(access);
            if !wanted.is_empty() {
                before = before.with(wanted);
                after = after.with(UsageSet::of(access.usage));
            }
            let Some(transient) = self.structure.transients[access.node as usize] else {
                continue;
            };
            match self.spans.iter_mut().find(|span| span.transient == transient) {
                Some(span) => span.last = index,
                None => {
                    self.spans.push(Span {
                        transient,
                        first: index,
                        last: index,
                    });
                    self.fresh.push(access.node);
                }
            }
            if self.fresh[first_fresh as usize..].contains(&access.node) {
                before = before.with(*reused);
                after = after.with(UsageSet::of(access.usage));
            }
        }
        for state in states.iter_mut() {
            state.pass_barrier(before, after);
        }
        for writes in [true, false] {
            for access in accesses().filter(|access| access.writes == writes) {
                states[access.node as usize].apply(access, index);
                if self.structure.is_transient(access) {
                    *reused = reused.with(UsageSet::of(access.usage));
                }
            }
        }
        self.levels.push(Level {
            steps: steps.start as u32..steps.end as u32,
            fresh: first_fresh..self.fresh.len() as u32,
            before,
            after,
        });
    }
}

#[cfg(test)]
#[path = "compile_tests.rs"]
mod tests;
