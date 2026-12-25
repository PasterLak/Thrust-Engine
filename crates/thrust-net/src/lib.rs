mod guest;
mod host;
mod line;
mod link;
mod peers;
#[cfg(not(target_family = "wasm"))]
mod seal;
mod seat;
mod shot;
mod storm;
#[cfg(test)]
mod tests;
mod wire;

pub use guest::{Forecast, Guest, GuestDesc, GuestState, GuestStats};
pub use host::{Authority, Host, HostDesc, PlayerStats};
#[cfg(not(target_family = "wasm"))]
pub use link::UdpLink;
pub use link::{Link, LoopLink, LoopNet};
pub use peers::{MOST_SEATS, Peers, PeersDesc, PeersState, PeersStats, Rewind, Turn};
#[cfg(not(target_family = "wasm"))]
pub use seal::{HostKeys, Key, Sealed, Trust};
pub use shot::{MOST_RECORD_BYTES, MOST_RECORDS, Quantum, Record, Shot};
pub use storm::{Storm, Weather};
pub use wire::{Reader, put_signed, put_varint};

pub const PACKET_BYTES: usize = 1200;
pub const MOST_COMMAND_BYTES: usize = 64;
pub const MOST_LETTER_BYTES: usize = 1 << 16;

pub(crate) mod kind {
    pub const HELLO: u8 = 1;
    pub const CHALLENGE: u8 = 2;
    pub const JOIN: u8 = 3;
    pub const WELCOME: u8 = 4;
    pub const FULL: u8 = 5;
    pub const DATA: u8 = 6;
    pub const BYE: u8 = 7;
}
