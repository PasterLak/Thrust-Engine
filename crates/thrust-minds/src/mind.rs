use crate::formula::{Ask, Formula};
use crate::read::Reader;
use crate::state::{LEVELS, State};
use crate::words::{Token, Words, wrong};
use crate::{Host, Status};
use thrust_core::Result;

#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Block {
    pub whens: Vec<When>,
    pub steps: Vec<Step>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct When {
    pub start: Formula,
    pub until: Option<Formula>,
    pub body: Block,
    pub line: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Step {
    Deed(usize),
    Wait(Formula, usize),
    Repeat(Formula, Block),
    If(Vec<(Option<Formula>, Block)>),
    Choose(Vec<(Formula, Block)>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mind {
    pub name: String,
    pub(crate) body: Block,
    pub(crate) deeds: Vec<Ask>,
}

pub fn read(text: &str) -> Result<Vec<Mind>> {
    let mut words = Words::new(text)?;
    let mut minds: Vec<Mind> = Vec::new();
    let mut reader = Reader {
        words: &mut words,
        deeds: Vec::new(),
    };
    while *reader.words.peek() != Token::End {
        let line = reader.words.line();
        let mind = reader.mind()?;
        if minds.iter().any(|other| other.name == mind.name) {
            return Err(wrong(line, format!("there are two minds {}", mind.name)));
        }
        minds.push(mind);
    }
    Ok(minds)
}

struct Turn<'m, 'h, H> {
    mind: &'m Mind,
    host: &'h mut H,
    state: &'h mut State,
    delta: f32,
    acted: bool,
}

impl Block {
    fn resolve(&mut self, find: &mut impl FnMut(&Ask) -> u32) {
        for when in &mut self.whens {
            when.start.resolve(find);
            if let Some(until) = &mut when.until {
                until.resolve(find);
            }
            when.body.resolve(find);
        }
        for step in &mut self.steps {
            match step {
                Step::Deed(_) => {}
                Step::Wait(formula, _) => formula.resolve(find),
                Step::Repeat(formula, body) => {
                    formula.resolve(find);
                    body.resolve(find);
                }
                Step::If(arms) => arms.iter_mut().for_each(|(ask, body)| {
                    if let Some(ask) = ask {
                        ask.resolve(find);
                    }
                    body.resolve(find);
                }),
                Step::Choose(wants) => wants.iter_mut().for_each(|(ask, body)| {
                    ask.resolve(find);
                    body.resolve(find);
                }),
            }
        }
    }
}

impl Mind {
    pub fn resolve(&mut self, mut find: impl FnMut(&Ask) -> u32) {
        self.body.resolve(&mut find);
        self.deeds.iter_mut().for_each(|deed| deed.resolve(&mut find));
    }

    pub fn deeds(&self) -> &[Ask] {
        &self.deeds
    }

    pub fn doing(&self, state: &State) -> Option<&Ask> {
        self.deeds.get(state.deed().checked_sub(1)?)
    }

    pub fn line(&self, state: &State) -> Option<usize> {
        self.line_in(&self.body, state, 0)
    }

    fn line_in(&self, block: &Block, state: &State, level: usize) -> Option<usize> {
        let branch = (level < LEVELS).then(|| state.branch(level))?.checked_sub(1)?;
        if let Some(when) = block.whens.get(branch) {
            return self.line_in(&when.body, state, level + 1).or(Some(when.line));
        }
        let inner = || {
            (level + 1 < LEVELS)
                .then(|| state.branch(level + 1))?
                .checked_sub(1)
        };
        let body = match block.steps.get(branch - block.whens.len())? {
            Step::Deed(id) => return self.deeds.get(id.checked_sub(1)?).map(|deed| deed.line),
            Step::Wait(_, line) => return Some(*line),
            Step::Repeat(_, body) => body,
            Step::If(arms) => &arms.get(inner()?)?.1,
            Step::Choose(wants) => &wants.get(inner()?)?.1,
        };
        self.line_in(body, state, level + 2)
    }

    pub fn step(&self, state: &mut State, delta: f32, host: &mut impl Host) -> Result<()> {
        let mut turn = Turn {
            mind: self,
            host,
            state,
            delta,
            acted: false,
        };
        let status = turn.block(&self.body, 0)?;
        if !turn.acted {
            turn.leave()?;
        }
        if status != Status::Busy {
            let deed = state.deed();
            state.enter(0, 0, 0);
            state.set_deed(deed);
        }
        Ok(())
    }
}

impl<H: Host> Turn<'_, '_, H> {
    fn leave(&mut self) -> Result<()> {
        let old = self.state.deed();
        self.state.set_deed(0);
        match old.checked_sub(1).and_then(|old| self.mind.deeds.get(old)) {
            Some(deed) => self.host.leave(deed),
            None => Ok(()),
        }
    }

    fn block(&mut self, block: &Block, level: usize) -> Result<Status> {
        let count = block.whens.len();
        for (index, when) in block.whens.iter().enumerate() {
            let inside = self.state.branch(level) == index + 1;
            let goes = match &when.until {
                Some(until) if inside => !until.is_true(self.host)?,
                _ => when.start.is_true(self.host)?,
            };
            let failed = self.state.count(level);
            if !goes {
                self.state.set_count(level, failed & !(1 << index));
                continue;
            }
            if failed & (1 << index) != 0 {
                continue;
            }
            if !inside {
                self.state.enter(level, index + 1, failed);
            }
            match self.block(&when.body, level + 1)? {
                Status::Busy => return Ok(Status::Busy),
                Status::Done => {
                    self.state.enter(level, 0, 0);
                    return Ok(Status::Busy);
                }
                Status::Failed => self.state.enter(level, 0, failed | (1 << index)),
            }
        }
        if block.steps.is_empty() {
            let empty = count == 0;
            return Ok(if empty { Status::Done } else { Status::Failed });
        }
        let (branch, failed) = (self.state.branch(level), self.state.count(level));
        if branch <= count {
            self.state.enter(level, count + 1, failed);
        }
        let mut at = branch.max(count + 1) - count - 1;
        while let Some(step) = block.steps.get(at) {
            match self.step(step, level + 1)? {
                Status::Done => {
                    at += 1;
                    self.state.enter(level, count + 1 + at, failed);
                }
                other => return Ok(other),
            }
        }
        Ok(Status::Done)
    }

    fn step(&mut self, step: &Step, level: usize) -> Result<Status> {
        match step {
            Step::Deed(id) => self.deed(*id),
            Step::Wait(seconds, _) => {
                let waited = self.state.timer() + self.delta;
                self.state.set_timer(waited);
                let over = waited >= seconds.value(self.host)?;
                Ok(if over { Status::Done } else { Status::Busy })
            }
            Step::Repeat(times, body) => {
                if self.state.branch(level) == 0 {
                    let times = times.value(self.host)?;
                    if times < 1.0 {
                        return Ok(Status::Done);
                    }
                    self.state.enter(level, 1, times as u32);
                }
                let left = self.state.count(level);
                match self.block(body, level + 1)? {
                    Status::Done if left > 1 => {
                        self.state.enter(level, 1, left - 1);
                        Ok(Status::Busy)
                    }
                    other => Ok(other),
                }
            }
            Step::If(arms) => {
                if self.state.branch(level) == 0 {
                    let mut chosen = arms.len();
                    for (index, (ask, _)) in arms.iter().enumerate() {
                        let yes = ask.as_ref().map_or(Ok(true), |ask| ask.is_true(self.host))?;
                        if yes {
                            chosen = index;
                            break;
                        }
                    }
                    self.state.enter(level, chosen + 1, 0);
                }
                match arms.get(self.state.branch(level) - 1) {
                    Some((_, body)) => self.block(body, level + 1),
                    None => Ok(Status::Done),
                }
            }
            Step::Choose(wants) => {
                if self.state.branch(level) == 0 {
                    let mut best = (0.0, 0);
                    for (index, (value, _)) in wants.iter().enumerate() {
                        let value = value.value(self.host)?;
                        if value > best.0 {
                            best = (value, index + 1);
                        }
                    }
                    if best.1 == 0 {
                        return Ok(Status::Failed);
                    }
                    self.state.enter(level, best.1, 0);
                }
                match wants.get(self.state.branch(level) - 1) {
                    Some((_, body)) => self.block(body, level + 1),
                    None => Ok(Status::Failed),
                }
            }
        }
    }

    fn deed(&mut self, id: usize) -> Result<Status> {
        let mind = self.mind;
        let fresh = self.state.deed() != id;
        if fresh {
            self.leave()?;
            self.state.set_deed(id);
        }
        let status = self.host.act(&mind.deeds[id - 1], fresh)?;
        if status == Status::Busy {
            self.acted = true;
        } else {
            self.state.set_deed(0);
        }
        Ok(status)
    }
}
