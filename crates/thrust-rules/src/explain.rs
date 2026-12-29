use crate::Value;
use crate::plan::{Cell, MOST_VARIABLES, Pattern, Rule, Step};
use crate::rules::{Relation, Rules};
use crate::solve::compares;
use std::fmt::{Display, Formatter};

pub(crate) const DEEPEST: usize = 16;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reason {
    pub fact: String,
    pub line: Option<usize>,
    pub because: Vec<Reason>,
}

pub(crate) type Guess = [Option<Value>; MOST_VARIABLES];

pub(crate) fn known(cell: Cell, guess: &Guess) -> Option<Value> {
    match cell {
        Cell::Known(value) => Some(value),
        Cell::Bound(slot) | Cell::Binds(slot) | Cell::Repeats(slot) => guess[slot],
        Cell::Any => None,
    }
}

pub(crate) fn agrees(pattern: &Pattern, row: &[Value], guess: &Guess) -> Option<Guess> {
    let mut guess = *guess;
    for (cell, found) in pattern.cells.iter().zip(row) {
        match (known(*cell, &guess), cell) {
            (Some(value), _) if value != *found => return None,
            (None, Cell::Bound(slot) | Cell::Binds(slot) | Cell::Repeats(slot)) => {
                guess[*slot] = Some(*found);
            }
            _ => {}
        }
    }
    Some(guess)
}

impl Rules {
    pub fn show(&self, relation: Relation, row: &[Value]) -> String {
        let values = row.iter().map(|value| match value {
            Value::Name(_) => self.text_of(*value).unwrap_or("?").to_owned(),
            Value::Number(number) => number.to_string(),
            Value::Thing(thing) => format!("#{thing}"),
        });
        let values = values.collect::<Vec<_>>().join(", ");
        let name = &self.relations[relation.0].name;
        if row.is_empty() {
            name.clone()
        } else {
            format!("{name}({values})")
        }
    }

    pub fn explain(&self, relation: Relation, row: &[Value]) -> Option<Reason> {
        self.reason(relation.0, row, 0)
    }

    fn reason(&self, relation: usize, row: &[Value], depth: usize) -> Option<Reason> {
        let mut reason = self.stated(relation, row)?;
        if depth == DEEPEST {
            return Some(reason);
        }
        if let Some((rule, taken)) = self.proof(relation, row) {
            reason.line = Some(rule.line);
            let parts = taken.iter().filter_map(|(input, place)| {
                self.reason(*input, self.relations[*input].now.row(*place), depth + 1)
            });
            reason.because = parts.collect();
        }
        Some(reason)
    }

    pub(crate) fn stated(&self, relation: usize, row: &[Value]) -> Option<Reason> {
        self.has(Relation(relation), row).then(|| Reason {
            fact: self.show(Relation(relation), row),
            line: None,
            because: Vec::new(),
        })
    }

    pub(crate) fn proof(&self, relation: usize, row: &[Value]) -> Option<(&Rule, Vec<(usize, usize)>)> {
        let state = &self.relations[relation];
        if !state.derived {
            return None;
        }
        let place = Some(row).filter(|row| row.len() == state.now.width());
        let place = place.and_then(|row| state.now.find(row))?;
        let stamp = state.now.rounds[place];
        for rule in self.rules.iter().filter(|rule| rule.head == relation) {
            let Some(guess) = agrees(&rule.whole.head, row, &[None; MOST_VARIABLES]) else {
                continue;
            };
            let mut taken = Vec::new();
            if self.proves(rule, 0, &guess, stamp, &mut taken) {
                return Some((rule, taken));
            }
        }
        None
    }

    fn proves(
        &self,
        rule: &Rule,
        step: usize,
        guess: &Guess,
        stamp: u32,
        taken: &mut Vec<(usize, usize)>,
    ) -> bool {
        let level = self.relations[rule.head].level;
        match rule.whole.steps.get(step) {
            None => true,
            Some(Step::Check(compare, cells)) => {
                let [Some(left), Some(right)] = cells.map(|cell| known(cell, guess)) else {
                    return false;
                };
                compares(*compare, left, right) && self.proves(rule, step + 1, guess, stamp, taken)
            }
            Some(Step::Unless {
                relation, pattern, ..
            }) => {
                let table = &self.relations[*relation].now;
                let mut rows = 0..table.len();
                !rows.any(|place| agrees(pattern, table.row(place), guess).is_some())
                    && self.proves(rule, step + 1, guess, stamp, taken)
            }
            Some(Step::Each {
                relation, pattern, ..
            }) => {
                let state = &self.relations[*relation];
                let earlier = |place: usize| state.level != level || state.now.rounds[place] < stamp;
                (0..state.now.len()).filter(|place| earlier(*place)).any(|place| {
                    let Some(guess) = agrees(pattern, state.now.row(place), guess) else {
                        return false;
                    };
                    taken.push((*relation, place));
                    let proved = self.proves(rule, step + 1, &guess, stamp, taken);
                    if !proved {
                        taken.pop();
                    }
                    proved
                })
            }
        }
    }
}

impl Reason {
    fn write(&self, form: &mut Formatter<'_>, depth: usize) -> std::fmt::Result {
        write!(form, "{:1$}{2}", "", depth * 2, self.fact)?;
        if let Some(line) = self.line {
            write!(form, ", line {line}")?;
        }
        for reason in &self.because {
            writeln!(form)?;
            reason.write(form, depth + 1)?;
        }
        Ok(())
    }
}

impl Display for Reason {
    fn fmt(&self, form: &mut Formatter<'_>) -> std::fmt::Result {
        self.write(form, 0)
    }
}
