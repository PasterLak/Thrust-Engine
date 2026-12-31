use crate::{Button, Key};

pub(crate) const WITH: usize = 2;
const JOINT: &str = " & ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo<T> {
    pub with: [Option<T>; WITH],
    pub last: T,
}

pub trait Part: Copy + PartialEq + 'static {
    const LEADS: &'static [Self];

    fn twin(self) -> Option<Self>;
    fn word(self) -> &'static str;
    fn from_word(word: &str) -> Option<Self>;
}

impl Part for Key {
    const LEADS: &'static [Self] = &[
        Self::Crouch,
        Self::RightControl,
        Self::Sprint,
        Self::RightShift,
        Self::LeftAlt,
        Self::RightAlt,
    ];

    fn twin(self) -> Option<Self> {
        let place = Self::LEADS.iter().position(|lead| *lead == self)?;
        Some(Self::LEADS[place ^ 1])
    }

    fn word(self) -> &'static str {
        self.name()
    }

    fn from_word(word: &str) -> Option<Self> {
        Self::from_name(word)
    }
}

impl Part for Button {
    const LEADS: &'static [Self] = &[
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
    ];

    fn twin(self) -> Option<Self> {
        None
    }

    fn word(self) -> &'static str {
        self.name()
    }

    fn from_word(word: &str) -> Option<Self> {
        Self::from_name(word)
    }
}

impl<T> From<T> for Combo<T> {
    fn from(last: T) -> Self {
        Self {
            with: [None, None],
            last,
        }
    }
}

impl<T: Copy> Combo<T> {
    pub const fn new(parts: &[T]) -> Self {
        assert!(!parts.is_empty() && parts.len() <= WITH + 1, "one to three parts");
        let mut with = [None; WITH];
        let mut place = 0;
        while place + 1 < parts.len() {
            with[place] = Some(parts[place]);
            place += 1;
        }
        Self {
            with,
            last: parts[parts.len() - 1],
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = T> {
        self.with.into_iter().flatten().chain([self.last])
    }
}

fn is_same<T: Part>(one: T, other: T) -> bool {
    one == other || one.twin() == Some(other)
}

impl<T: Part> Combo<T> {
    pub(crate) fn leads(&self) -> usize {
        self.with.iter().flatten().count()
    }

    pub(crate) fn is_ready(&self, held: impl Fn(T) -> bool) -> bool {
        let down = |part: &T| held(*part) || part.twin().is_some_and(&held);
        self.with.iter().flatten().all(down)
    }

    pub(crate) fn is_like(&self, other: &Self) -> bool {
        let known = |part: &T| other.with.iter().flatten().any(|own| is_same(*own, *part));
        self.last == other.last && self.leads() == other.leads() && self.with.iter().flatten().all(known)
    }

    pub(crate) fn gathered(last: T, held: impl Fn(T) -> bool) -> Self {
        let mut combo = Self::from(last);
        let mut place = 0;
        for lead in T::LEADS {
            let known = combo.with.iter().flatten().any(|own| is_same(*own, *lead));
            if place < WITH && !is_same(*lead, last) && !known && held(*lead) {
                combo.with[place] = Some(*lead);
                place += 1;
            }
        }
        combo
    }

    pub(crate) fn text(&self) -> String {
        let words: Vec<_> = self.parts().map(Part::word).collect();
        words.join(JOINT)
    }

    pub(crate) fn from_text(text: &str) -> Option<Self> {
        let parts: Option<Vec<_>> = text.split(JOINT).map(T::from_word).collect();
        let parts = parts.filter(|parts| parts.len() <= WITH + 1)?;
        Some(Self::new(&parts))
    }
}
