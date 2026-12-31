use crate::Value;
use crate::rules::{Rules, State};
use crate::solve::Source;
use crate::table::Table;
use thrust_core::Result;

const SHARE: usize = 8;
const FEWEST: usize = 8;
const LAST_STAMP: u32 = u32::MAX / 2;

fn missing(table: &Table, other: &Table, found: &mut Table, most: usize) -> bool {
    for place in 0..table.len() {
        let (row, code) = (table.row(place), table.code_at(place));
        if other.find_coded(row, code).is_some() {
            continue;
        }
        if found.len() == most {
            return false;
        }
        found.add_coded(row, code, 0);
    }
    true
}

impl State {
    fn most_traced(&self) -> usize {
        self.now.len() / SHARE + FEWEST
    }

    pub fn forget(&mut self) {
        self.came.clear();
        self.gone.clear();
        self.traced = true;
    }

    pub fn lose_track(&mut self) {
        self.forget();
        self.traced = false;
    }

    pub fn note(&mut self, row: &[Value], came: bool) {
        self.dirty = true;
        if !self.traced {
            return;
        }
        let (own, other) = if came {
            (&mut self.came, &mut self.gone)
        } else {
            (&mut self.gone, &mut self.came)
        };
        match other.find(row) {
            Some(place) => other.remove(place),
            None => {
                own.add(row, 0);
            }
        }
        if self.came.len() + self.gone.len() > self.most_traced() {
            self.lose_track();
        }
    }

    pub fn compare(&mut self) {
        self.forget();
        self.changed = !self.now.is_copy_of(&self.old);
        if !self.changed {
            return;
        }
        let most = self.most_traced();
        self.came.reserve(most);
        self.gone.reserve(most);
        let whole = missing(&self.now, &self.old, &mut self.came, most)
            && missing(&self.old, &self.now, &mut self.gone, most);
        if !whole {
            self.lose_track();
            return;
        }
        self.changed = self.came.len() + self.gone.len() > 0;
    }

    fn settle_changes(&mut self) {
        for place in self.kept..self.now.len() {
            let (row, code) = (self.now.row(place), self.now.code_at(place));
            match self.gone.find_coded(row, code) {
                Some(known) => self.gone.remove(known),
                None => {
                    self.came.add_coded(row, code, 0);
                }
            }
        }
        self.changed = self.came.len() + self.gone.len() > 0;
    }
}

impl Rules {
    pub(crate) fn can_follow(&self, number: usize) -> bool {
        let level = &self.levels[number];
        let mut inputs = level.rules.iter().flat_map(|rule| &self.rules[*rule].inputs);
        level.stamp < LAST_STAMP
            && inputs.all(|(input, _)| {
                let state = &self.relations[*input];
                state.level == number + 1 || !state.changed || state.traced
            })
    }

    pub(crate) fn derive_changes(&mut self, number: usize, work: &mut usize) -> Result<()> {
        for place in &self.levels[number].relations {
            self.relations[*place].forget();
            self.spans[*place] = [0; 2];
        }
        self.meet_changes(number, true, work)?;
        while self.advance(number, true) {
            self.spread(number, true, work)?;
        }
        for place in &self.levels[number].relations {
            let state = &mut self.relations[*place];
            for row in 0..state.gone.len() {
                let known = state.now.find_coded(state.gone.row(row), state.gone.code_at(row));
                if let Some(known) = known {
                    state.now.remove(known);
                }
            }
            state.kept = state.now.len();
            self.spans[*place] = [state.kept; 2];
        }
        for turn in 0..self.levels[number].rules.len() {
            let rule = self.levels[number].rules[turn];
            let lost = self.relations[self.rules[rule].head].gone.len();
            if lost > 0 {
                self.apply(rule, Source::Again([0, lost]), work)?;
            }
        }
        self.meet_changes(number, false, work)?;
        while self.advance(number, false) {
            self.spread(number, false, work)?;
        }
        for place in &self.levels[number].relations {
            self.relations[*place].settle_changes();
        }
        Ok(())
    }

    fn meet_changes(&mut self, number: usize, before: bool, work: &mut usize) -> Result<()> {
        for turn in 0..self.levels[number].rules.len() {
            let rule = self.levels[number].rules[turn];
            for variant in 0..self.rules[rule].fresh.len() {
                let (input, holds) = self.rules[rule].inputs[variant];
                let state = &self.relations[input];
                let gone = holds == before;
                let rows = if gone { state.gone.len() } else { state.came.len() };
                if state.level != number + 1 && rows > 0 {
                    let source = Source::Changed {
                        variant,
                        gone,
                        before,
                        span: [0, rows],
                    };
                    self.apply(rule, source, work)?;
                }
            }
        }
        Ok(())
    }
}
