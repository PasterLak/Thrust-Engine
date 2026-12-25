use crate::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub panel: Color,
    pub edge: Color,
    pub widget: Color,
    pub lit: Color,
    pub accent: Color,
    pub text: Color,
    pub faint: Color,
    pub shade: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub scale: f32,
    pub letters: f32,
    pub title: f32,
    pub row: f32,
    pub gap: f32,
    pub margin: f32,
    pub radius: f32,
    pub paint: Paint,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            panel: [18, 22, 30, 235],
            edge: [70, 80, 98, 255],
            widget: [38, 45, 58, 255],
            lit: [62, 74, 96, 255],
            accent: [232, 158, 62, 255],
            text: [236, 240, 246, 255],
            faint: [150, 160, 176, 255],
            shade: [0, 0, 0, 150],
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            scale: 1.0,
            letters: 18.0,
            title: 28.0,
            row: 40.0,
            gap: 8.0,
            margin: 20.0,
            radius: 8.0,
            paint: Paint::default(),
        }
    }
}

impl Look {
    pub fn for_size(size: [f32; 2]) -> Self {
        Self {
            scale: (size[1] / 1080.0).min(size[0] / 1280.0).max(0.5),
            ..Self::default()
        }
    }

    pub(crate) fn px(&self, value: f32) -> f32 {
        (value * self.scale).round()
    }
}

pub(crate) fn mix(from: Color, to: Color, part: f32) -> Color {
    std::array::from_fn(|channel| {
        let [from, to] = [from[channel], to[channel]].map(f32::from);
        (from + (to - from) * part.clamp(0.0, 1.0)).round() as u8
    })
}

pub(crate) fn faded(color: Color, part: f32) -> Color {
    let [red, green, blue, alpha] = color;
    [red, green, blue, (f32::from(alpha) * part) as u8]
}
