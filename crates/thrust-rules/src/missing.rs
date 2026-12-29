use crate::Value;
use crate::explain::{DEEPEST, Guess, Reason, agrees, known};
use crate::plan::{Cell, MOST_VARIABLES, Pattern, Rule, Step};
use crate::read::Compare;
use crate::rules::{Relation, Rules};
use crate::solve::compares;

const MOST_PARTS: usize = 96;
const MOST_WORK: usize = 1 << 16;

type Wanted = Vec<Option<Value>>;

struct Search {
    path: Vec<(usize, Wanted)>,
    parts: usize,
    work: usize,
}

struct Stop<'a> {
    rule: &'a Rule,
    step: usize,
    guess: Guess,
}

fn wanted(pattern: &Pattern, guess: &Guess) -> Wanted {
    let cells = pattern.cells[..pattern.width].iter();
    cells.map(|cell| known(*cell, guess)).collect()
}

fn begins(head: &Pattern, row: &[Option<Value>]) -> Option<Guess> {
    let mut guess = [None; MOST_VARIABLES];
    for (cell, value) in head.cells.iter().zip(row) {
        let Some(value) = value else { continue };
        match (known(*cell, &guess), cell) {
            (Some(own), _) if own != *value => return None,
            (None, Cell::Bound(slot) | Cell::Binds(slot) | Cell::Repeats(slot)) => {
                guess[*slot] = Some(*value);
            }
            _ => {}
        }
    }
    Some(guess)
}

impl Search {
    fn new() -> Self {
        Self {
            path: Vec::new(),
            parts: MOST_PARTS,
            work: MOST_WORK,
        }
    }

    fn part(&mut self) -> bool {
        let left = self.parts > 0;
        self.parts = self.parts.saturating_sub(1);
        left
    }

    fn step(&mut self) -> bool {
        let left = self.work > 0;
        self.work = self.work.saturating_sub(1);
        left
    }
}

impl Rules {
    pub fn explain_missing(&self, relation: Relation, row: &[Option<Value>]) -> Option<Reason> {
        let table = &self.relations[relation.0].now;
        if table.width() != row.len() || self.find(relation, row).next().is_some() {
            return None;
        }
        Some(self.missing(relation.0, row, &mut Search::new()))
    }

    pub fn explain_whole(&self, relation: Relation, row: &[Value]) -> Option<Reason> {
        self.whole(relation.0, row, 0, &mut Search::new())
    }

    fn whole(&self, relation: usize, row: &[Value], depth: usize, search: &mut Search) -> Option<Reason> {
        let mut reason = self.stated(relation, row)?;
        if depth == DEEPEST {
            return Some(reason);
        }
        let Some((rule, taken)) = self.proof(relation, row) else {
            return Some(reason);
        };
        reason.line = Some(rule.line);
        let mut guess = agrees(&rule.whole.head, row, &[None; MOST_VARIABLES])?;
        let mut taken = taken.into_iter();
        for step in &rule.whole.steps {
            match step {
                Step::Each {
                    relation, pattern, ..
                } => {
                    let (_, place) = taken.next()?;
                    let row = self.relations[*relation].now.row(place);
                    guess = agrees(pattern, row, &guess)?;
                    if search.part() {
                        reason
                            .because
                            .extend(self.whole(*relation, row, depth + 1, search));
                    }
                }
                Step::Unless {
                    relation, pattern, ..
                } if search.part() => {
                    let row = wanted(pattern, &guess);
                    reason.because.push(self.missing(*relation, &row, search));
                }
                _ => {}
            }
        }
        Some(reason)
    }

    fn missing(&self, relation: usize, row: &[Option<Value>], search: &mut Search) -> Reason {
        let mut reason = Reason {
            fact: format!("not {}", self.show_wanted(relation, row)),
            line: None,
            because: Vec::new(),
        };
        let own = (relation, row.to_vec());
        if search.path.len() == DEEPEST || search.path.contains(&own) {
            return reason;
        }
        search.path.push(own);
        let rules = self.rules.iter().filter(|rule| rule.head == relation);
        let mut stops: Vec<_> = rules
            .filter_map(|rule| {
                let guess = begins(&rule.whole.head, row)?;
                let mut stop = Stop { rule, step: 0, guess };
                self.follow(&mut stop, 0, &guess, search);
                Some(stop)
            })
            .collect();
        stops.sort_by_key(|stop| std::cmp::Reverse(stop.step));
        for stop in stops {
            if !search.part() {
                break;
            }
            let Some(mut part) = self.stopped(&stop, search) else {
                continue;
            };
            part.line = Some(stop.rule.line);
            if !reason.because.contains(&part) {
                reason.because.push(part);
            }
        }
        search.path.pop();
        reason
    }

    fn follow(&self, stop: &mut Stop<'_>, step: usize, guess: &Guess, search: &mut Search) {
        if step > stop.step {
            (stop.step, stop.guess) = (step, *guess);
        }
        match stop.rule.whole.steps.get(step) {
            Some(Step::Each {
                relation, pattern, ..
            }) => {
                let table = &self.relations[*relation].now;
                for place in 0..table.len() {
                    if !search.step() {
                        break;
                    }
                    if let Some(guess) = agrees(pattern, table.row(place), guess) {
                        self.follow(stop, step + 1, &guess, search);
                    }
                }
            }
            Some(Step::Unless {
                relation, pattern, ..
            }) => {
                if self
                    .find(Relation(*relation), &wanted(pattern, guess))
                    .next()
                    .is_none()
                {
                    self.follow(stop, step + 1, guess, search);
                }
            }
            Some(Step::Check(compare, cells)) => {
                if let [Some(left), Some(right)] = cells.map(|cell| known(cell, guess))
                    && compares(*compare, left, right)
                {
                    self.follow(stop, step + 1, guess, search);
                }
            }
            None => {}
        }
    }

    fn stopped(&self, stop: &Stop<'_>, search: &mut Search) -> Option<Reason> {
        match stop.rule.whole.steps.get(stop.step)? {
            Step::Each {
                relation, pattern, ..
            } => Some(self.missing(*relation, &wanted(pattern, &stop.guess), search)),
            Step::Unless {
                relation, pattern, ..
            } => {
                let row = wanted(pattern, &stop.guess);
                let row = self.find(Relation(*relation), &row).next()?;
                self.whole(*relation, row, search.path.len(), search)
            }
            Step::Check(compare, cells) => {
                let sign = match compare {
                    Compare::Less => "<",
                    Compare::LessOrEqual => "<=",
                    Compare::More => ">",
                    Compare::MoreOrEqual => ">=",
                    Compare::Equal => "=",
                    Compare::Different => "!=",
                };
                let [left, right] = cells.map(|cell| self.word(known(cell, &stop.guess)));
                Some(Reason {
                    fact: format!("not {left} {sign} {right}"),
                    line: None,
                    because: Vec::new(),
                })
            }
        }
    }

    fn word(&self, value: Option<Value>) -> String {
        match value {
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::Thing(thing)) => format!("#{thing}"),
            Some(name) => self.text_of(name).unwrap_or("?").to_owned(),
            None => "_".to_owned(),
        }
    }

    fn show_wanted(&self, relation: usize, row: &[Option<Value>]) -> String {
        let name = &self.relations[relation].name;
        if row.is_empty() {
            return name.clone();
        }
        let words: Vec<_> = row.iter().map(|value| self.word(*value)).collect();
        format!("{name}({})", words.join(", "))
    }
}
