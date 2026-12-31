use crate::{Player, Step};
use thrust_core::{Error, Result};

pub const MOST_CALLS: u32 = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When {
    Above(usize, f32),
    Below(usize, f32),
    Called(u32),
    Past(f32),
    Passing,
    Ended,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub from: Option<usize>,
    pub to: usize,
    pub when: Vec<When>,
    pub fade: f32,
    pub in_phase: bool,
}

impl Rule {
    pub fn new(from: Option<usize>, to: usize, when: impl Into<Vec<When>>, fade: f32) -> Self {
        Self {
            from,
            to,
            when: when.into(),
            fade,
            in_phase: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Graph {
    rules: Vec<Rule>,
    order: Vec<u32>,
    first: Vec<u32>,
    values: usize,
    pub patience: f32,
}

#[derive(Clone, Debug)]
pub struct Course {
    values: Vec<f32>,
    called: [f32; MOST_CALLS as usize],
    calls: u32,
    phase: f32,
    ended: bool,
}

impl Graph {
    pub fn new(states: usize, values: usize, rules: Vec<Rule>) -> Result<Self> {
        let wrong = |rule: usize, text: &str| {
            let text = format!("rule {rule} of an animation graph {text}");
            Err(Error::new("animation.graph", text))
        };
        for (index, rule) in rules.iter().enumerate() {
            if rule.to >= states || rule.from.is_some_and(|from| from >= states) {
                return wrong(index, "names a state that does not exist");
            }
            if rule.when.is_empty() {
                return wrong(index, "has no condition and would never rest");
            }
            for when in &rule.when {
                match when {
                    When::Above(value, _) | When::Below(value, _) if *value >= values => {
                        return wrong(index, "reads a value that does not exist");
                    }
                    When::Called(call) if *call >= MOST_CALLS => {
                        return wrong(index, "waits for a call above 31");
                    }
                    _ => {}
                }
            }
        }
        let (mut order, mut first) = (Vec::new(), vec![0]);
        for state in 0..states {
            let own = rules
                .iter()
                .enumerate()
                .filter(|(_, rule)| rule.from == Some(state) || rule.from.is_none() && rule.to != state);
            order.extend(own.map(|(index, _)| index as u32));
            first.push(order.len() as u32);
        }
        Ok(Self {
            rules,
            order,
            first,
            values,
            patience: 0.2,
        })
    }

    pub fn course(&self) -> Course {
        Course {
            values: vec![0.0; self.values],
            called: [0.0; MOST_CALLS as usize],
            calls: 0,
            phase: 0.0,
            ended: false,
        }
    }

    fn of(&self, state: usize) -> &[u32] {
        let ends = self.first.get(state).zip(self.first.get(state + 1));
        ends.map_or(&[], |(from, to)| &self.order[*from as usize..*to as usize])
    }
}

impl Course {
    pub fn set(&mut self, value: usize, to: f32) {
        if let Some(value) = self.values.get_mut(value) {
            *value = to;
        }
    }

    pub fn call(&mut self, call: u32) {
        if call < MOST_CALLS {
            self.calls |= 1 << call;
            self.called[call as usize] = 0.0;
        }
    }

    fn holds(&self, when: When, phase: f32) -> bool {
        match when {
            When::Above(value, limit) => self.values[value] > limit,
            When::Below(value, limit) => self.values[value] < limit,
            When::Called(call) => self.calls >> call & 1 != 0,
            When::Past(share) => phase >= share,
            When::Passing => (phase * 2.0) as u32 != (self.phase * 2.0) as u32,
            When::Ended => self.ended,
        }
    }

    pub fn follow(&mut self, graph: &Graph, player: &mut Player, last: Step, delta: f32) -> Option<usize> {
        self.ended |= last.ended;
        let phase = player.phase();
        let found = graph.of(player.state()).iter().find_map(|index| {
            let rule = &graph.rules[*index as usize];
            let holds = rule.when.iter().all(|when| self.holds(*when, phase));
            holds.then_some((*index as usize, rule))
        });
        if let Some((_, rule)) = found {
            for when in &rule.when {
                if let When::Called(call) = when {
                    self.calls &= !(1 << call);
                }
            }
            self.ended = false;
            player.start(rule.to, rule.fade, if rule.in_phase { phase } else { 0.0 });
        }
        self.phase = player.phase();
        let mut waiting = self.calls;
        while waiting != 0 {
            let call = waiting.trailing_zeros();
            waiting &= waiting - 1;
            self.called[call as usize] += delta;
            if self.called[call as usize] > graph.patience {
                self.calls &= !(1 << call);
            }
        }
        found.map(|(index, _)| index)
    }
}

#[cfg(test)]
mod tests;
