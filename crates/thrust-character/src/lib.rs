mod character;
mod gaits;
mod mannequin;
mod solid;

pub use character::{Around, Character, Contact, Footing, Input, Memory, Outcome, Settings};
pub use gaits::{Gait, RUN, WALK};
pub use mannequin::Mannequin;
pub use thrust_animation::Ground;
pub use thrust_physics::{Bone, Place};

pub const LEFT_STEP: u32 = 0;
pub const RIGHT_STEP: u32 = 1;
