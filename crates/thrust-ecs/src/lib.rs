#![allow(unsafe_code, clippy::missing_safety_doc)]
mod access;
mod archetype;
mod bundle;
mod chunk;
mod codecs;
mod commands;
mod component;
mod entity;
mod family;
mod param;
mod query;
mod resource;
mod retype;
mod schedule;
mod snapshot;
mod sparse;
mod structure;
mod system;
mod wire;
mod world;

#[doc(hidden)]
pub use access::SystemAccess;
pub use bundle::{Bundle, BundleSink};
pub use codecs::{Adapted, Codecs, Layout};
pub use commands::{Commands, NewEntity, Target};
pub use component::{Component, Storage};
pub use entity::Entity;
pub use family::{Children, Family};
pub use param::{Local, RandomStream, SystemParam};
pub use query::{
    Changed, Mut, Query, QueryData, QueryFilter, QueryIter, QueryState, ReadOnlyQuery, SliceQuery, With,
    Without,
};
pub use resource::{Res, ResMut, Resource};
pub use retype::KnownType;
pub use schedule::{Schedule, ScheduleBuilder, SystemId};
pub use system::{IntoSystem, System, SystemOutput};
pub use world::{World, WorldLimits, WorldMemory};
