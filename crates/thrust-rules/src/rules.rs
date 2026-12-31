use crate::Value;
use crate::plan::{Names, Rule, Step, compile};
use crate::read::{Atom, Term, read, wrong};
use crate::table::Table;
use std::collections::HashMap;
use thrust_core::{Error, Result};

pub(crate) const MOST_COLUMNS: usize = 8;
const FROM_TEXT: u32 = 0;
const FROM_HOST: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Relation(pub(crate) usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    pub facts: usize,
    pub work: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            facts: 1 << 16,
            work: 1 << 22,
        }
    }
}

pub(crate) struct State {
    pub name: String,
    pub now: Table,
    pub old: Table,
    pub came: Table,
    pub gone: Table,
    pub traced: bool,
    pub kept: usize,
    pub derived: bool,
    pub changed: bool,
    pub level: usize,
    sized: bool,
    declared: bool,
    stated: bool,
    pub dirty: bool,
}

pub(crate) struct Level {
    pub relations: Vec<usize>,
    pub rules: Vec<usize>,
    pub stamp: u32,
}

pub struct Rules {
    pub(crate) relations: Vec<State>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) levels: Vec<Level>,
    pub(crate) limits: Limits,
    pub(crate) stale: bool,
    pub(crate) found: Vec<Value>,
    pub(crate) codes: Vec<u32>,
    pub(crate) spans: Vec<[usize; 2]>,
    names: Vec<String>,
    numbers: HashMap<String, u32>,
}

impl State {
    fn new(name: &str, width: usize) -> Self {
        Self {
            name: name.to_owned(),
            now: Table::new(width),
            old: Table::new(width),
            came: Table::new(width),
            gone: Table::new(width),
            traced: false,
            kept: 0,
            derived: false,
            changed: false,
            level: 0,
            sized: true,
            declared: false,
            stated: false,
            dirty: false,
        }
    }
}

fn unfit(state: &State, width: usize) -> Error {
    let has = state.now.width();
    let text = format!("{} has {has} columns, not {width}", state.name);
    Error::new("rules.relation", text)
}

impl Names for Rules {
    fn relation(&mut self, name: &str, width: usize, line: usize) -> Result<Relation> {
        self.place(name, width).map_err(|error| wrong(line, error))
    }

    fn name(&mut self, name: &str) -> Value {
        Rules::name(self, name)
    }
}

impl Rules {
    fn empty(limits: Limits) -> Self {
        Self {
            relations: Vec::new(),
            rules: Vec::new(),
            levels: Vec::new(),
            limits,
            stale: true,
            found: Vec::new(),
            codes: Vec::new(),
            spans: Vec::new(),
            names: Vec::new(),
            numbers: HashMap::new(),
        }
    }

    pub fn new(text: &str, limits: Limits) -> Result<Self> {
        let mut rules = Self::empty(limits);
        rules.fill(text)?;
        Ok(rules)
    }

    pub fn reload(&mut self, text: &str) -> Result<()> {
        let mut fresh = Self::empty(self.limits);
        for name in &self.names {
            fresh.name(name);
        }
        for state in &self.relations {
            let mut other = State::new(&state.name, state.now.width());
            (other.declared, other.sized) = (state.declared, state.declared);
            fresh.relations.push(other);
        }
        fresh.fill(text)?;
        for (place, state) in self.relations.iter().enumerate() {
            if state.derived {
                continue;
            }
            for row in 0..state.now.len() {
                if state.now.rounds[row] == FROM_HOST {
                    fresh.put(Relation(place), state.now.row(row))?;
                }
            }
        }
        for (state, other) in self.relations.iter_mut().zip(&mut fresh.relations) {
            if state.derived && other.derived && state.now.width() == other.now.width() {
                std::mem::swap(&mut state.now, &mut other.now);
            }
        }
        *self = fresh;
        self.index();
        Ok(())
    }

    fn fill(&mut self, text: &str) -> Result<()> {
        let clauses = read(text)?;
        for clause in clauses.iter().filter(|clause| !clause.body.is_empty()) {
            let rule = compile(clause, self)?;
            self.relations[rule.head].derived = true;
            self.rules.push(rule);
        }
        for clause in clauses.iter().filter(|clause| clause.body.is_empty()) {
            let place = self.place_of(&clause.head, clause.line)?;
            if self.relations[place].derived {
                let rule = compile(clause, self)?;
                self.rules.push(rule);
                continue;
            }
            let row = clause.head.terms.iter().map(|term| match term {
                Term::Name(name) => Ok(Rules::name(self, name)),
                Term::Number(number) => Ok(Value::Number(*number)),
                Term::Variable(_) => Err(wrong(clause.line, "a fact holds a variable")),
            });
            let row = row.collect::<Result<Vec<_>>>()?;
            self.relations[place].stated = true;
            self.insert(place, &row, FROM_TEXT)?;
        }
        self.arrange()?;
        self.index();
        Ok(())
    }

    fn place_of(&mut self, atom: &Atom, line: usize) -> Result<usize> {
        let place = self.place(&atom.relation, atom.terms.len());
        Ok(place.map_err(|error| wrong(line, error))?.0)
    }

    fn place(&mut self, name: &str, width: usize) -> Result<Relation> {
        if width > MOST_COLUMNS {
            let text = format!("{name} has more than {MOST_COLUMNS} columns");
            return Err(Error::new("rules.relation", text));
        }
        let known = self.relations.iter().position(|state| state.name == name);
        let Some(place) = known else {
            self.relations.push(State::new(name, width));
            return Ok(Relation(self.relations.len() - 1));
        };
        let state = &mut self.relations[place];
        if !state.sized {
            *state = State::new(name, width);
        }
        if state.now.width() != width {
            return Err(unfit(state, width));
        }
        Ok(Relation(place))
    }

    fn index(&mut self) {
        for rule in &self.rules {
            for plan in rule.fresh.iter().chain([&rule.whole, &rule.again]) {
                for step in &plan.steps {
                    if let Step::Each { relation, mask, .. } | Step::Unless { relation, mask, .. } = step {
                        let state = &mut self.relations[*relation];
                        for table in [&mut state.now, &mut state.old, &mut state.gone] {
                            table.index(*mask);
                        }
                    }
                }
            }
        }
    }

    pub fn relation(&mut self, name: &str, columns: usize) -> Result<Relation> {
        let relation = self.place(name, columns)?;
        self.relations[relation.0].declared = true;
        Ok(relation)
    }

    pub fn name(&mut self, name: &str) -> Value {
        if let Some(number) = self.numbers.get(name) {
            return Value::Name(*number);
        }
        let number = self.names.len() as u32;
        self.names.push(name.to_owned());
        self.numbers.insert(name.to_owned(), number);
        Value::Name(number)
    }

    pub fn text_of(&self, value: Value) -> Option<&str> {
        match value {
            Value::Name(name) => self.names.get(name as usize).map(String::as_str),
            _ => None,
        }
    }

    pub fn undefined(&self) -> impl Iterator<Item = &str> {
        let missing = |state: &&State| !(state.derived || state.stated || state.declared) && state.sized;
        self.relations
            .iter()
            .filter(missing)
            .map(|state| state.name.as_str())
    }

    fn given(&self, relation: Relation, width: usize) -> Result<&State> {
        let state = &self.relations[relation.0];
        if state.derived {
            let text = format!("{} follows from rules and cannot be set", state.name);
            return Err(Error::new("rules.relation", text));
        }
        if state.now.width() != width {
            return Err(unfit(state, width));
        }
        Ok(state)
    }

    fn insert(&mut self, place: usize, row: &[Value], source: u32) -> Result<()> {
        let state = &mut self.relations[place];
        if let Some(known) = state.now.find(row) {
            state.now.rounds[known] = source;
            return Ok(());
        }
        if state.now.len() == self.limits.facts {
            return Err(too_many(self.limits.facts, &state.name));
        }
        state.now.add(row, source);
        state.note(row, true);
        Ok(())
    }

    pub fn put(&mut self, relation: Relation, row: &[Value]) -> Result<()> {
        self.given(relation, row.len())?;
        self.insert(relation.0, row, FROM_HOST)
    }

    pub fn remove(&mut self, relation: Relation, row: &[Value]) -> Result<bool> {
        self.given(relation, row.len())?;
        let state = &mut self.relations[relation.0];
        let Some(place) = state.now.find(row) else {
            return Ok(false);
        };
        state.now.remove(place);
        state.note(row, false);
        Ok(true)
    }

    pub fn set(&mut self, relation: Relation, row: &[Value]) -> Result<()> {
        self.given(relation, row.len())?;
        let state = &mut self.relations[relation.0];
        if state.now.find(row).is_some() || row.is_empty() {
            return self.put(relation, row);
        }
        let index = state.now.index((1 << (row.len() - 1)) - 1);
        let keys = &row[..row.len() - 1];
        while let Some(place) = {
            let mut same = state.now.matching(index, row);
            same.find(|place| &state.now.row(*place)[..keys.len()] == keys)
        } {
            let mut lost = [Value::Number(0); MOST_COLUMNS];
            let lost = &mut lost[..row.len()];
            lost.copy_from_slice(state.now.row(place));
            state.now.remove(place);
            state.note(lost, false);
        }
        self.put(relation, row)
    }

    pub fn clear(&mut self, relation: Relation) -> Result<()> {
        let width = self.relations[relation.0].now.width();
        self.given(relation, width)?;
        let state = &mut self.relations[relation.0];
        state.dirty |= state.now.len() > 0;
        state.now.clear();
        state.lose_track();
        Ok(())
    }

    pub(crate) fn settle(&mut self) {
        for state in &mut self.relations {
            state.changed = std::mem::take(&mut state.dirty);
            if state.derived {
                state.forget();
            }
        }
    }

    pub fn has(&self, relation: Relation, row: &[Value]) -> bool {
        let table = &self.relations[relation.0].now;
        table.width() == row.len() && table.find(row).is_some()
    }

    pub fn rows(&self, relation: Relation) -> impl Iterator<Item = &[Value]> {
        let table = &self.relations[relation.0].now;
        (0..table.len()).map(|place| table.row(place))
    }

    pub fn find<'a>(
        &'a self,
        relation: Relation,
        wanted: &'a [Option<Value>],
    ) -> impl Iterator<Item = &'a [Value]> {
        let fits = move |row: &&[Value]| {
            let mut pairs = row.iter().zip(wanted);
            row.len() == wanted.len()
                && pairs.all(|(value, wanted)| wanted.is_none_or(|wanted| wanted == *value))
        };
        self.rows(relation).filter(fits)
    }

    pub fn changed(&self, relation: Relation) -> bool {
        self.relations[relation.0].changed
    }

    pub fn appeared(&self, relation: Relation) -> impl Iterator<Item = &[Value]> {
        let state = &self.relations[relation.0];
        let fresh = move |row: &&[Value]| match state.traced {
            true => state.came.find(row).is_some(),
            false => state.old.find(row).is_none(),
        };
        let shown = state.changed && state.derived;
        self.rows(relation).filter(move |row| shown && fresh(row))
    }

    pub fn bytes(&self) -> usize {
        let tables = self
            .relations
            .iter()
            .flat_map(|state| [&state.now, &state.old, &state.came, &state.gone])
            .map(Table::bytes);
        tables.sum::<usize>() + self.found.capacity() * size_of::<Value>() + self.codes.capacity() * 4
    }
}

pub(crate) fn too_many(limit: usize, name: &str) -> Error {
    Error::new("rules.limit", format!("more than {limit} facts of {name}"))
}
