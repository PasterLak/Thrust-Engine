mod formula;
mod mind;
mod read;
mod state;
mod words;

pub use formula::{Arg, Ask, Formula, UNRESOLVED};
pub use mind::{Mind, read};
pub use state::{LEVELS, State};

use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Busy,
    Done,
    Failed,
}

pub trait Host {
    fn value(&mut self, ask: &Ask) -> Result<f32>;

    fn act(&mut self, deed: &Ask, fresh: bool) -> Result<Status>;

    fn leave(&mut self, _deed: &Ask) -> Result<()> {
        Ok(())
    }
}
