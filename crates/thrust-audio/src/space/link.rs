use super::tape::Tape;
use super::{Limits, Room, TAPS};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use thrust_core::math::Vec3;

const PACKETS: usize = 3;

#[derive(Clone, Copy, Default)]
pub(super) struct Bounce {
    pub way: Vec3,
    pub distance: f32,
    pub level: f32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cue {
    pub way: Vec3,
    pub gain: f32,
    pub send: f32,
    pub octave: f32,
    pub speed: f32,
    pub pace: f32,
    pub stop: bool,
}

pub(super) struct Start {
    pub slot: usize,
    pub tape: Tape,
    pub wait: f32,
}

pub(super) struct Packet {
    pub starts: Vec<Start>,
    pub cues: Vec<Cue>,
    pub spent: Vec<(usize, Tape)>,
    pub room: Room,
    pub bounces: [Bounce; TAPS],
    pub volume: f32,
    pub heard: usize,
}

pub(super) struct End {
    pub to: SyncSender<Box<Packet>>,
    pub from: Receiver<Box<Packet>>,
}

impl Packet {
    fn new(limits: Limits) -> Self {
        Self {
            starts: Vec::with_capacity(limits.sounds),
            cues: vec![Cue::default(); limits.sounds],
            spent: Vec::with_capacity(limits.sounds),
            room: Room::OUTSIDE,
            bounces: [Bounce::default(); TAPS],
            volume: 1.0,
            heard: 0,
        }
    }

    pub fn bytes(limits: Limits) -> usize {
        let each = size_of::<Start>() + size_of::<Cue>() + size_of::<(usize, Tape)>();
        PACKETS * (size_of::<Self>() + limits.sounds * each)
    }
}

pub(super) fn link(limits: Limits) -> (End, End, Box<Packet>) {
    let (to_mixer, from_space) = sync_channel(PACKETS);
    let (to_space, from_mixer) = sync_channel(PACKETS);
    for _ in 1..PACKETS {
        let _ = to_space.try_send(Box::new(Packet::new(limits)));
    }
    let space = End {
        to: to_mixer,
        from: from_mixer,
    };
    let mixer = End {
        to: to_space,
        from: from_space,
    };
    (space, mixer, Box::new(Packet::new(limits)))
}
