use crate::Value;
use crate::read::{Clause, Compare, Literal, Term, wrong};
use crate::rules::{MOST_COLUMNS, Relation};
use thrust_core::Result;

pub(crate) const MOST_VARIABLES: usize = 16;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cell {
    Known(Value),
    Bound(usize),
    Binds(usize),
    Repeats(usize),
    Any,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Pattern {
    pub cells: [Cell; MOST_COLUMNS],
    pub width: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum Step {
    Each {
        relation: usize,
        mask: u32,
        pattern: Pattern,
    },
    Unless {
        relation: usize,
        mask: u32,
        pattern: Pattern,
    },
    Check(Compare, [Cell; 2]),
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub steps: Vec<Step>,
    pub head: Pattern,
}

pub(crate) struct Rule {
    pub head: usize,
    pub line: usize,
    pub inputs: Vec<(usize, bool)>,
    pub whole: Plan,
    pub fresh: Vec<(usize, Plan)>,
}

pub(crate) trait Names {
    fn relation(&mut self, name: &str, width: usize, line: usize) -> Result<Relation>;
    fn name(&mut self, name: &str) -> Value;
}

struct Variables<'a> {
    names: Vec<&'a str>,
    bound: u32,
    line: usize,
}

impl<'a> Variables<'a> {
    fn slot(&mut self, name: &'a str) -> Result<usize> {
        if let Some(slot) = self.names.iter().position(|other| *other == name) {
            return Ok(slot);
        }
        if self.names.len() == MOST_VARIABLES {
            return Err(wrong(
                self.line,
                format!("more than {MOST_VARIABLES} variables in a rule"),
            ));
        }
        self.names.push(name);
        Ok(self.names.len() - 1)
    }

    fn knows(&self, term: &Term) -> bool {
        let Term::Variable(name) = term else {
            return true;
        };
        let slot = self.names.iter().position(|other| other == name);
        slot.is_some_and(|slot| self.bound >> slot & 1 != 0)
    }

    fn cell(&mut self, term: &'a Term, names: &mut dyn Names) -> Result<Cell> {
        Ok(match term {
            Term::Name(name) => Cell::Known(names.name(name)),
            Term::Number(number) => Cell::Known(Value::Number(*number)),
            Term::Variable(name) if name == "_" => Cell::Any,
            Term::Variable(name) if self.knows(term) => Cell::Bound(self.slot(name)?),
            Term::Variable(name) => Cell::Binds(self.slot(name)?),
        })
    }

    fn pattern(&mut self, terms: &'a [Term], names: &mut dyn Names) -> Result<(Pattern, u32)> {
        let mut cells = [Cell::Any; MOST_COLUMNS];
        let (mut mask, mut added) = (0, 0u32);
        for (column, term) in terms.iter().enumerate() {
            cells[column] = match self.cell(term, names)? {
                Cell::Binds(slot) if added >> slot & 1 != 0 => Cell::Repeats(slot),
                Cell::Binds(slot) => {
                    added |= 1 << slot;
                    Cell::Binds(slot)
                }
                cell => cell,
            };
            if matches!(cells[column], Cell::Known(_) | Cell::Bound(_)) {
                mask |= 1 << column;
            }
        }
        self.bound |= added;
        let width = terms.len();
        Ok((Pattern { cells, width }, mask))
    }
}

fn plan(clause: &Clause, first: Option<usize>, names: &mut dyn Names) -> Result<Plan> {
    let mut variables = Variables {
        names: Vec::new(),
        bound: 0,
        line: clause.line,
    };
    let mut waiting: Vec<_> = (0..clause.body.len())
        .filter(|place| Some(*place) != first)
        .collect();
    if let Some(first) = first {
        waiting.insert(0, first);
    }
    let mut steps = Vec::new();
    while !waiting.is_empty() {
        let ready = waiting.iter().position(|place| match &clause.body[*place] {
            Literal::Holds(_) => false,
            Literal::Fails(atom) => atom
                .terms
                .iter()
                .all(|term| is_any(term) || variables.knows(term)),
            Literal::Compares(_, terms) => terms.iter().all(|term| variables.knows(term)),
        });
        let holds = |place: &usize| matches!(clause.body[*place], Literal::Holds(_));
        let Some(next) = ready.or_else(|| waiting.iter().position(holds)) else {
            let text = "a variable after not or in a comparison stands in no other condition";
            return Err(wrong(clause.line, text));
        };
        steps.push(match &clause.body[waiting.remove(next)] {
            Literal::Compares(compare, [left, right]) => {
                let cells = [variables.cell(left, names)?, variables.cell(right, names)?];
                Step::Check(*compare, cells)
            }
            Literal::Holds(atom) => {
                let relation = names.relation(&atom.relation, atom.terms.len(), clause.line)?.0;
                let (pattern, mask) = variables.pattern(&atom.terms, names)?;
                Step::Each {
                    relation,
                    mask,
                    pattern,
                }
            }
            Literal::Fails(atom) => {
                let relation = names.relation(&atom.relation, atom.terms.len(), clause.line)?.0;
                let (pattern, mask) = variables.pattern(&atom.terms, names)?;
                Step::Unless {
                    relation,
                    mask,
                    pattern,
                }
            }
        });
    }
    let terms = &clause.head.terms;
    if let Some(term) = terms.iter().find(|term| is_any(term) || !variables.knows(term)) {
        let Term::Variable(name) = term else {
            unreachable!()
        };
        let text = format!("{name} of the result stands in no condition");
        return Err(wrong(clause.line, text));
    }
    let (head, _) = variables.pattern(terms, names)?;
    Ok(Plan { steps, head })
}

fn is_any(term: &Term) -> bool {
    matches!(term, Term::Variable(name) if name == "_")
}

pub(crate) fn compile(clause: &Clause, names: &mut dyn Names) -> Result<Rule> {
    let line = clause.line;
    let head = names
        .relation(&clause.head.relation, clause.head.terms.len(), line)?
        .0;
    let mut inputs = Vec::new();
    let mut fresh = Vec::new();
    for (place, literal) in clause.body.iter().enumerate() {
        let (atom, holds) = match literal {
            Literal::Holds(atom) => (atom, true),
            Literal::Fails(atom) => (atom, false),
            Literal::Compares(..) => continue,
        };
        let input = names.relation(&atom.relation, atom.terms.len(), line)?.0;
        inputs.push((input, holds));
        if holds {
            fresh.push((inputs.len() - 1, plan(clause, Some(place), names)?));
        }
    }
    Ok(Rule {
        head,
        line,
        inputs,
        whole: plan(clause, None, names)?,
        fresh,
    })
}
