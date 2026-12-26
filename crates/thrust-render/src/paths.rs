use thrust_core::bytemuck::{Pod, Zeroable};

const MOST_BOUNCES: u32 = 64;
const MOST_PANES: u32 = 64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PathSettings {
    pub bounces: u32,
    pub panes: u32,
    pub detailed_bounces: u32,
    pub room_bounces: u32,
    pub sure_bounces: u32,
    pub brightest: f32,
    pub spread: f32,
    pub fine: bool,
    pub denoise: f32,
    pub first_sample: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct PathData {
    bounces: u32,
    panes: u32,
    detailed_bounces: u32,
    room_bounces: u32,
    sure_bounces: u32,
    brightest: f32,
    spread: f32,
    fine: u32,
    denoise: f32,
    first_sample: u32,
    spare: [u32; 2],
}

impl Default for PathSettings {
    fn default() -> Self {
        Self {
            bounces: 7,
            panes: 12,
            detailed_bounces: 2,
            room_bounces: 3,
            sure_bounces: 3,
            brightest: 14.0,
            spread: 0.02,
            fine: false,
            denoise: 0.4,
            first_sample: 0,
        }
    }
}

impl PathSettings {
    pub fn fine() -> Self {
        Self {
            bounces: 32,
            panes: 32,
            detailed_bounces: 5,
            room_bounces: 8,
            sure_bounces: 8,
            brightest: 150.0,
            spread: 0.006,
            fine: true,
            denoise: 0.15,
            first_sample: 0,
        }
    }

    pub(crate) fn data(&self) -> PathData {
        PathData {
            bounces: self.bounces.clamp(1, MOST_BOUNCES),
            panes: self.panes.min(MOST_PANES),
            detailed_bounces: self.detailed_bounces,
            room_bounces: self.room_bounces,
            sure_bounces: self.sure_bounces.max(1),
            brightest: self.brightest.max(0.0),
            spread: self.spread.max(1e-4),
            fine: u32::from(self.fine),
            denoise: self.denoise.max(0.0),
            first_sample: self.first_sample,
            spare: [0; 2],
        }
    }
}
