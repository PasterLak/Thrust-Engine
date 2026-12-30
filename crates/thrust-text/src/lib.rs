mod faces;
mod phrases;
mod plural;
mod setter;
mod simple;
mod wrap;

pub use phrases::{Phrases, Value};
pub use plural::{Plural, form, forms};
pub use setter::{Line, Setter, Sign};
pub use simple::is_simple;
pub use wrap::{Align, TAB_SPACES, cut, is_hidden, next_line, reads_from_right};
