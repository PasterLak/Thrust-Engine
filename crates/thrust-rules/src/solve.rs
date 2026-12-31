use crate::Value;
use crate::plan::{Cell, MOST_VARIABLES, Pattern, Plan, Step};
use crate::read::{Compare, wrong};
use crate::rules::{Level, MOST_COLUMNS, Rules, State, too_many};
use thrust_core::{Error, Result};

const NOTHING: Value = Value::Number(0);

pub(crate) type Bindings = [Value; MOST_VARIABLES];

fn value(cell: Cell, bindings: &Bindings) -> Value {
    match cell {
        Cell::Known(value) => value,
        Cell::Bound(slot) | Cell::Binds(slot) | Cell::Repeats(slot) => bindings[slot],
        Cell::Any => NOTHING,
    }
}

fn fits(pattern: &Pattern, row: &[Value], bindings: &mut Bindings) -> bool {
    pattern.cells.iter().zip(row).all(|(cell, found)| match cell {
        Cell::Any => true,
        Cell::Binds(slot) => {
            bindings[*slot] = *found;
            true
        }
        cell => value(*cell, bindings) == *found,
    })
}

pub(crate) fn compares(compare: Compare, left: Value, right: Value) -> bool {
    match compare {
        Compare::Equal => left == right,
        Compare::Different => left != right,
        _ => {
            let (Value::Number(left), Value::Number(right)) = (left, right) else {
                return false;
            };
            match compare {
                Compare::Less => left < right,
                Compare::LessOrEqual => left <= right,
                Compare::More => left > right,
                _ => left >= right,
            }
        }
    }
}

struct Search<'a> {
    relations: &'a [State],
    plan: &'a Plan,
    target: &'a State,
    span: Option<[usize; 2]>,
    found: &'a mut Vec<Value>,
    codes: &'a mut Vec<u32>,
    work: &'a mut usize,
    most: usize,
}

impl Search<'_> {
    fn probe(&self, pattern: &Pattern, bindings: &Bindings) -> [Value; MOST_COLUMNS] {
        pattern.cells.map(|cell| value(cell, bindings))
    }

    fn go(&mut self, step: usize, bindings: &mut Bindings) -> Result<()> {
        let Some(now) = self.plan.steps.get(step) else {
            return self.keep(bindings);
        };
        match now {
            Step::Check(compare, [left, right]) => {
                if compares(*compare, value(*left, bindings), value(*right, bindings)) {
                    self.go(step + 1, bindings)?;
                }
            }
            Step::Unless {
                relation,
                mask,
                pattern,
            } => {
                let table = &self.relations[*relation].now;
                let probe = self.probe(pattern, bindings);
                let index = table.index_of(*mask).unwrap_or(0);
                let mut rows = table.matching(index, &probe[..pattern.width]);
                if !rows.any(|place| fits(pattern, table.row(place), bindings)) {
                    self.go(step + 1, bindings)?;
                }
            }
            Step::Each {
                relation,
                mask,
                pattern,
            } => {
                let table = &self.relations[*relation].now;
                if let Some([start, end]) = self.span.filter(|_| step == 0) {
                    for place in start..end {
                        self.visit(step, pattern, table.row(place), bindings)?;
                    }
                } else if *mask == 0 {
                    for place in 0..table.len() {
                        self.visit(step, pattern, table.row(place), bindings)?;
                    }
                } else {
                    let probe = self.probe(pattern, bindings);
                    let index = table.index_of(*mask).unwrap_or(0);
                    for place in table.matching(index, &probe[..pattern.width]) {
                        self.visit(step, pattern, table.row(place), bindings)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn visit(
        &mut self,
        step: usize,
        pattern: &Pattern,
        row: &[Value],
        bindings: &mut Bindings,
    ) -> Result<()> {
        if *self.work == 0 {
            return Err(Error::new(
                "rules.limit",
                "the rules take more steps than allowed",
            ));
        }
        *self.work -= 1;
        if fits(pattern, row, bindings) {
            self.go(step + 1, bindings)?;
        }
        Ok(())
    }

    fn keep(&mut self, bindings: &Bindings) -> Result<()> {
        let head = &self.plan.head;
        let row = head.cells.map(|cell| value(cell, bindings));
        let row = &row[..head.width];
        let code = self.target.now.code(row);
        if self.target.now.find_coded(row, code).is_some() {
            return Ok(());
        }
        if self.codes.len() == self.most {
            return Err(too_many(self.most, &self.target.name));
        }
        self.found.extend_from_slice(row);
        self.codes.push(code);
        Ok(())
    }
}

impl Rules {
    pub(crate) fn arrange(&mut self) -> Result<()> {
        let count = self.relations.len();
        let mut deep = vec![0usize; count];
        let mut reach = vec![vec![false; count]; count];
        for rule in &self.rules {
            for (input, _) in &rule.inputs {
                reach[rule.head][*input] = true;
            }
        }
        for middle in 0..count {
            let beyond = reach[middle].clone();
            for row in &mut reach {
                if row[middle] {
                    for (own, other) in row.iter_mut().zip(&beyond) {
                        *own |= other;
                    }
                }
            }
        }
        for rule in &self.rules {
            let around = |input: usize| reach[input][rule.head];
            if let Some((input, _)) = rule.inputs.iter().find(|(input, holds)| !holds && around(*input)) {
                let name = &self.relations[*input].name;
                return Err(wrong(rule.line, format!("not {name} depends on its own result")));
            }
        }
        for (place, row) in reach.iter().enumerate() {
            let reached = |(other, reached): &(usize, &bool)| **reached || *other == place;
            deep[place] = row.iter().enumerate().filter(reached).count();
        }
        let mut order: Vec<_> = (0..count)
            .filter(|place| self.relations[*place].derived)
            .collect();
        order.sort_by_key(|place| (deep[*place], *place));
        self.levels.clear();
        for place in order {
            let known = self.levels.iter().position(|level| {
                let other = level.relations[0];
                reach[place][other] && reach[other][place]
            });
            let level = known.unwrap_or(self.levels.len());
            if known.is_none() {
                self.levels.push(Level {
                    relations: Vec::new(),
                    rules: Vec::new(),
                });
            }
            self.levels[level].relations.push(place);
            self.relations[place].level = level + 1;
        }
        for (number, rule) in self.rules.iter().enumerate() {
            let level = self.relations[rule.head].level;
            self.levels[level - 1].rules.push(number);
        }
        self.spans = vec![[0; 2]; count];
        Ok(())
    }

    pub fn solve(&mut self) -> Result<()> {
        self.settle();
        let all = std::mem::replace(&mut self.stale, true);
        let mut work = self.limits.work;
        for number in 0..self.levels.len() {
            let rules = &self.levels[number].rules;
            let mut inputs = rules.iter().flat_map(|rule| &self.rules[*rule].inputs);
            if all || inputs.any(|(input, _)| self.relations[*input].changed) {
                self.derive(number, &mut work)?;
            }
        }
        self.stale = false;
        Ok(())
    }

    fn derive(&mut self, number: usize, work: &mut usize) -> Result<()> {
        for place in &self.levels[number].relations {
            let state = &mut self.relations[*place];
            std::mem::swap(&mut state.now, &mut state.old);
            state.now.clear();
            self.spans[*place] = [0; 2];
        }
        let mut stamp = 0;
        for turn in 0..self.levels[number].rules.len() {
            self.apply(self.levels[number].rules[turn], None, &mut stamp, work)?;
        }
        while self.advance(number) {
            for turn in 0..self.levels[number].rules.len() {
                let rule = self.levels[number].rules[turn];
                for variant in 0..self.rules[rule].fresh.len() {
                    let input = self.rules[rule].inputs[self.rules[rule].fresh[variant].0].0;
                    if self.relations[input].level == number + 1 {
                        self.apply(rule, Some((variant, self.spans[input])), &mut stamp, work)?;
                    }
                }
            }
        }
        for place in &self.levels[number].relations {
            let state = &mut self.relations[*place];
            state.changed = !state.now.holds_the_same(&state.old);
        }
        Ok(())
    }

    fn advance(&mut self, number: usize) -> bool {
        let mut fresh = false;
        for place in &self.levels[number].relations {
            let end = self.relations[*place].now.len();
            let start = self.spans[*place][1];
            self.spans[*place] = [start, end];
            fresh |= end > start;
        }
        fresh
    }

    fn apply(
        &mut self,
        number: usize,
        fresh: Option<(usize, [usize; 2])>,
        stamp: &mut u32,
        work: &mut usize,
    ) -> Result<()> {
        let rule = &self.rules[number];
        self.found.clear();
        self.codes.clear();
        let mut search = Search {
            relations: &self.relations,
            plan: fresh.map_or(&rule.whole, |(variant, _)| &rule.fresh[variant].1),
            target: &self.relations[rule.head],
            span: fresh.map(|(_, span)| span),
            found: &mut self.found,
            codes: &mut self.codes,
            work,
            most: self.limits.facts,
        };
        search.go(0, &mut [NOTHING; MOST_VARIABLES])?;
        let state = &mut self.relations[rule.head];
        let width = state.now.width();
        for (place, code) in self.codes.iter().enumerate() {
            *stamp += 1;
            state
                .now
                .add_coded(&self.found[place * width..][..width], *code, *stamp);
        }
        if state.now.len() > self.limits.facts {
            return Err(too_many(self.limits.facts, &state.name));
        }
        Ok(())
    }
}
