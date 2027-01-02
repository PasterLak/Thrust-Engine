use crate::lamp_shadows::FRESH_FACES;

const LARGEST_SCALE: f32 = 2.0;
const MOST_FACES: u32 = 96;
const MOST_STEPS: u32 = 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quality {
    pub render_scale: f32,
    pub frame_budget: f32,
    pub early_depth: bool,
    pub samples: u32,
    pub shadow_side: u32,
    pub shadow_cascades: u32,
    pub shadow_distance: f32,
    pub fresh_shadows: bool,
    pub shadow_taps: u32,
    pub lamps_per_cell: u32,
    pub normal_maps: bool,
    pub anisotropy: f32,
    pub texture_side: u32,
    pub texture_megabytes: u32,
    pub smallest_pixels: f32,
    pub studio: bool,
    pub roofs: bool,
    pub lamp_shadows: u32,
    pub lamp_shadow_side: u32,
    pub reflections: u32,
    pub mirror_scale: f32,
    pub occlusion: bool,
    pub soft_shadows: bool,
    pub shafts: u32,
    pub motion_blur: u32,
}

impl Quality {
    pub fn desktop() -> Self {
        Self {
            render_scale: 1.0,
            frame_budget: 0.0,
            early_depth: true,
            samples: 4,
            shadow_side: 2048,
            shadow_cascades: 3,
            shadow_distance: 160.0,
            fresh_shadows: false,
            shadow_taps: 8,
            lamps_per_cell: 8,
            normal_maps: true,
            anisotropy: 8.0,
            texture_side: 2048,
            texture_megabytes: 512,
            smallest_pixels: 0.7,
            studio: false,
            roofs: false,
            lamp_shadows: 0,
            lamp_shadow_side: 512,
            reflections: 0,
            mirror_scale: 0.0,
            occlusion: false,
            soft_shadows: false,
            shafts: 0,
            motion_blur: 0,
        }
    }

    pub fn phone() -> Self {
        Self {
            render_scale: 0.7,
            frame_budget: 0.0,
            early_depth: false,
            samples: 2,
            shadow_side: 1024,
            shadow_cascades: 2,
            shadow_distance: 60.0,
            fresh_shadows: false,
            shadow_taps: 1,
            lamps_per_cell: 4,
            normal_maps: false,
            anisotropy: 2.0,
            texture_side: 512,
            texture_megabytes: 96,
            smallest_pixels: 1.5,
            studio: false,
            roofs: false,
            lamp_shadows: 0,
            lamp_shadow_side: 512,
            reflections: 0,
            mirror_scale: 0.0,
            occlusion: false,
            soft_shadows: false,
            shafts: 0,
            motion_blur: 0,
        }
    }

    pub fn checked(mut self, samples: u32, largest: u32) -> Self {
        self.render_scale = self.render_scale.clamp(0.25, LARGEST_SCALE);
        self.frame_budget = self.frame_budget.max(0.0);
        self.samples = self.samples.clamp(1, samples);
        self.shadow_side = self.shadow_side.clamp(256, largest.min(4096));
        self.shadow_cascades = self.shadow_cascades.clamp(1, 4);
        self.shadow_distance = self.shadow_distance.max(5.0);
        self.shadow_taps = self.shadow_taps.clamp(1, 16);
        self.lamps_per_cell = if self.lamps_per_cell > 4 { 8 } else { 4 };
        self.texture_side = self.texture_side.clamp(64, largest);
        self.anisotropy = self.anisotropy.max(1.0);
        self.lamp_shadows = self.lamp_shadows.min(MOST_FACES);
        self.lamp_shadow_side = self.lamp_shadow_side.clamp(64, 2048.min(largest));
        self.reflections = self.reflections.min(1024).next_power_of_two() * u32::from(self.reflections > 0);
        self.mirror_scale = self.mirror_scale.clamp(0.0, 1.0);
        self.shafts = self.shafts.min(MOST_STEPS);
        self.motion_blur = self.motion_blur.min(MOST_STEPS);
        if self.studio {
            (self.occlusion, self.soft_shadows, self.shafts, self.motion_blur) = (false, false, 0, 0);
            (self.lamp_shadows, self.reflections, self.mirror_scale) = (0, 0, 0.0);
        }
        self
    }

    pub(crate) fn views(&self) -> usize {
        let lamps = if self.lamp_shadows > 0 { FRESH_FACES } else { 0 };
        let others = usize::from(self.reflections > 0) + usize::from(self.mirror_scale > 0.0);
        let films = usize::from(!self.studio);
        1 + self.shadow_cascades as usize + lamps + others + films
    }

    pub fn lamp_layers(&self) -> u32 {
        self.lamps_per_cell / 4
    }
}

impl Default for Quality {
    fn default() -> Self {
        Self::desktop()
    }
}
