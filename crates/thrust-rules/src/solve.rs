use crate::Value;
use crate::plan::{Cell, MOST_VARIABLES, Pattern, Plan, Step};
use crate::read::{Compare, wrong};
use crate::rules::{Level, MOST_COLUMNS, Rules, State, too_many};
use crate::table::Table;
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

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Whole,
    Added {
        variant: usize,
        span: [usize; 2],
    },
    Changed {
        variant: usize,
        gone: bool,
        before: bool,
        span: [usize; 2],
    },
    Again([usize; 2]),
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Now,
    Before,
    Earlier(u32),
}

struct Search<'a, const CHANGES: bool> {
    relations: &'a [State],
    plan: &'a Plan,
    target: &'a State,
    first: Option<(&'a Table, [usize; 2])>,
    view: View,
    proved: bool,
    found: &'a mut Vec<Value>,
    codes: &'a mut Vec<u32>,
    work: &'a mut usize,
    most: usize,
}

impl<'a, const CHANGES: bool> Search<'a, CHANGES> {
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
                let state = &self.relations[*relation];
                let probe = self.probe(pattern, bindings);
                let probe = &probe[..pattern.width];
                let mut fitting = |table: &Table, counts: fn(&State, &[Value]) -> bool| {
                    let mut rows = table.matching(table.index_of(*mask).unwrap_or(0), probe);
                    rows.any(|place| {
                        let row = table.row(place);
                        fits(pattern, row, bindings) && counts(state, row)
                    })
                };
                let stands = if CHANGES && self.view == View::Before {
                    fitting(&state.now, |state, row| state.came.find(row).is_none())
                        || fitting(&state.gone, |_, _| true)
                } else {
                    fitting(&state.now, |_, _| true)
                };
                if !stands {
                    self.go(step + 1, bindings)?;
                }
            }
            Step::Each {
                relation,
                mask,
                pattern,
            } => {
                let state = &self.relations[*relation];
                if let Some((table, [start, end])) = self.first.filter(|_| step == 0) {
                    for place in start..end {
                        self.visit(step, pattern, table.row(place), bindings)?;
                    }
                } else {
                    let own = state.level == self.target.level;
                    let checked = (CHANGES && own && matches!(self.view, View::Earlier(_))).then_some(state);
                    self.meet(step, &state.now, (*mask, pattern, checked), bindings)?;
                    if CHANGES && self.view == View::Before && !own {
                        self.meet(step, &state.gone, (*mask, pattern, None), bindings)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn meet(
        &mut self,
        step: usize,
        table: &'a Table,
        (mask, pattern, checked): (u32, &Pattern, Option<&State>),
        bindings: &mut Bindings,
    ) -> Result<()> {
        let stands = |view: View, place: usize| match (view, checked) {
            (View::Earlier(stamp), Some(state)) => {
                state.now.rounds[place] < stamp
                    && state
                        .gone
                        .find_coded(table.row(place), table.code_at(place))
                        .is_none()
            }
            _ => true,
        };
        if mask == 0 {
            for place in 0..table.len() {
                if CHANGES && self.proved {
                    break;
                }
                if !CHANGES || stands(self.view, place) {
                    self.visit(step, pattern, table.row(place), bindings)?;
                }
            }
            return Ok(());
        }
        let probe = self.probe(pattern, bindings);
        let index = table.index_of(mask).unwrap_or(0);
        for place in table.matching(index, &probe[..pattern.width]) {
            if CHANGES && self.proved {
                break;
            }
            if !CHANGES || stands(self.view, place) {
                self.visit(step, pattern, table.row(place), bindings)?;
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
        if CHANGES && matches!(self.view, View::Earlier(_)) {
            self.proved = true;
            return Ok(());
        }
        let head = &self.plan.head;
        let row = head.cells.map(|cell| value(cell, bindings));
        let row = &row[..head.width];
        let code = self.target.now.code(row);
        let before = CHANGES && self.view == View::Before;
        let known = self.target.now.find_coded(row, code).is_some();
        if known != before || (before && self.target.gone.find_coded(row, code).is_some()) {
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
                    stamp: 0,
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
            if !all && !inputs.any(|(input, _)| self.relations[*input].changed) {
                continue;
            }
            if !all && self.can_follow(number) {
                self.derive_changes(number, &mut work)?;
            } else {
                self.derive(number, &mut work)?;
            }
        }
        for state in self.relations.iter_mut().filter(|state| !state.derived) {
            state.forget();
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
        self.levels[number].stamp = 0;
        for turn in 0..self.levels[number].rules.len() {
            self.apply(self.levels[number].rules[turn], Source::Whole, work)?;
        }
        while self.advance(number, false) {
            self.spread(number, false, work)?;
        }
        for place in &self.levels[number].relations {
            self.relations[*place].compare();
        }
        Ok(())
    }

    pub(crate) fn advance(&mut self, number: usize, before: bool) -> bool {
        let mut fresh = false;
        for place in &self.levels[number].relations {
            let state = &self.relations[*place];
            let end = if before { state.gone.len() } else { state.now.len() };
            let start = self.spans[*place][1];
            self.spans[*place] = [start, end];
            fresh |= end > start;
        }
        fresh
    }

    pub(crate) fn spread(&mut self, number: usize, before: bool, work: &mut usize) -> Result<()> {
        for turn in 0..self.levels[number].rules.len() {
            let rule = self.levels[number].rules[turn];
            for variant in 0..self.rules[rule].fresh.len() {
                let input = self.rules[rule].inputs[variant].0;
                let span = self.spans[input];
                if self.relations[input].level != number + 1 || span[0] == span[1] {
                    continue;
                }
                let source = if before {
                    Source::Changed {
                        variant,
                        gone: true,
                        before,
                        span,
                    }
                } else {
                    Source::Added { variant, span }
                };
                self.apply(rule, source, work)?;
            }
        }
        Ok(())
    }

    pub(crate) fn apply(&mut self, number: usize, source: Source, work: &mut usize) -> Result<()> {
        let rule = &self.rules[number];
        self.found.clear();
        self.codes.clear();
        let input = |variant: usize| &self.relations[rule.inputs[variant].0];
        let (plan, first, before) = match source {
            Source::Whole => (&rule.whole, None, false),
            Source::Added { variant, span } => {
                (&rule.fresh[variant], Some((&input(variant).now, span)), false)
            }
            Source::Changed {
                variant,
                gone,
                before,
                span,
            } => {
                let state = input(variant);
                let table = if gone { &state.gone } else { &state.came };
                (&rule.fresh[variant], Some((table, span)), before)
            }
            Source::Again(span) => (&rule.again, Some((&self.relations[rule.head].gone, span)), false),
        };
        let (relations, target) = (&self.relations, &self.relations[rule.head]);
        let (found, codes, most) = (&mut self.found, &mut self.codes, self.limits.facts);
        let bindings = &mut [NOTHING; MOST_VARIABLES];
        if before {
            Search::<true> {
                relations,
                plan,
                target,
                first,
                view: View::Before,
                proved: false,
                found,
                codes,
                work,
                most,
            }
            .go(0, bindings)?;
        } else {
            Search::<false> {
                relations,
                plan,
                target,
                first,
                view: View::Now,
                proved: false,
                found,
                codes,
                work,
                most,
            }
            .go(0, bindings)?;
        }
        if before {
            return self.lose(rule.head, work);
        }
        let state = &mut self.relations[rule.head];
        let stamp = &mut self.levels[state.level - 1].stamp;
        let table = &mut state.now;
        let width = table.width();
        for (place, code) in self.codes.iter().enumerate() {
            *stamp += 1;
            table.add_coded(&self.found[place * width..][..width], *code, *stamp);
        }
        if table.len() > self.limits.facts {
            return Err(too_many(self.limits.facts, &state.name));
        }
        Ok(())
    }

    fn lose(&mut self, head: usize, work: &mut usize) -> Result<()> {
        let width = self.relations[head].now.width();
        for at in 0..self.codes.len() {
            let row = at * width..(at + 1) * width;
            let code = self.codes[at];
            let known = self.relations[head]
                .now
                .find_coded(&self.found[row.clone()], code);
            let Some(place) = known else {
                continue;
            };
            if !self.still_follows(head, place, work)? {
                self.relations[head].gone.add_coded(&self.found[row], code, 0);
            }
        }
        Ok(())
    }

    fn still_follows(&self, head: usize, place: usize, work: &mut usize) -> Result<bool> {
        let target = &self.relations[head];
        for rule in &self.levels[target.level - 1].rules {
            let rule = &self.rules[*rule];
            if rule.head != head {
                continue;
            }
            let mut search = Search::<true> {
                relations: &self.relations,
                plan: &rule.again,
                target,
                first: Some((&target.now, [place, place + 1])),
                view: View::Earlier(target.now.rounds[place]),
                proved: false,
                found: &mut Vec::new(),
                codes: &mut Vec::new(),
                work,
                most: 0,
            };
            search.go(0, &mut [NOTHING; MOST_VARIABLES])?;
            if search.proved {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
