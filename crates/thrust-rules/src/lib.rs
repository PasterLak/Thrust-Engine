mod explain;
mod follow;
mod missing;
mod plan;
mod read;
mod rules;
mod solve;
mod table;

pub use explain::Reason;
pub use rules::{Limits, Relation, Rules};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Value {
    Name(u32),
    Number(i64),
    Thing(u64),
}

impl From<i64> for Value {
    fn from(number: i64) -> Self {
        Self::Number(number)
    }
}

impl From<i32> for Value {
    fn from(number: i32) -> Self {
        Self::Number(i64::from(number))
    }
}
