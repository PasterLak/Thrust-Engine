use std::collections::VecDeque;

const FOLD_WINDOW: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub cursor: u64,
    pub code: &'static str,
    pub text: String,
    pub first_step: u64,
    pub last_step: u64,
    pub count: u32,
}

pub struct EventLog {
    events: VecDeque<Event>,
    limit: usize,
    cursor: u64,
    step: u64,
}

impl EventLog {
    pub fn new(limit: usize) -> Self {
        Self {
            events: VecDeque::new(),
            limit: limit.max(1),
            cursor: 0,
            step: 0,
        }
    }

    pub fn set_step(&mut self, step: u64) {
        self.step = step;
    }

    pub fn push(&mut self, code: &'static str, text: impl Into<String>) {
        let text = text.into();
        self.cursor += 1;
        let recent = self.events.len().saturating_sub(FOLD_WINDOW);
        let same = (recent..self.events.len())
            .rev()
            .find(|&index| self.events[index].code == code && self.events[index].text == text);
        let event = match same.and_then(|index| self.events.remove(index)) {
            Some(event) => Event {
                cursor: self.cursor,
                last_step: self.step,
                count: event.count.saturating_add(1),
                ..event
            },
            None => Event {
                cursor: self.cursor,
                code,
                text,
                first_step: self.step,
                last_step: self.step,
                count: 1,
            },
        };
        if self.events.len() == self.limit {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    pub fn since(&self, cursor: u64) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(move |event| event.cursor > cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_folded_and_the_log_is_bounded() {
        let mut log = EventLog::new(3);
        for step in 0..100 {
            log.set_step(step);
            log.push("door.stuck", "door 4");
            log.push("door.stuck", "door 5");
        }
        let events: Vec<_> = log.since(0).collect();
        assert_eq!(events.len(), 2);
        assert_eq!(
            (events[1].first_step, events[1].last_step, events[1].count),
            (0, 99, 100)
        );
        let cursor = log.cursor();
        (0..9).for_each(|index| log.push("door.open", format!("door {index}")));
        let texts: Vec<_> = log.since(cursor).map(|event| event.text.as_str()).collect();
        assert_eq!(texts, ["door 6", "door 7", "door 8"]);
    }
}
