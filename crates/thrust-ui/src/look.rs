use crate::{Color, PictureId, Rect};

const LEAST_SIDE: f32 = 320.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub panel: Color,
    pub edge: Color,
    pub widget: Color,
    pub lit: Color,
    pub accent: Color,
    pub danger: Color,
    pub text: Color,
    pub faint: Color,
    pub shade: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nine {
    pub picture: PictureId,
    pub size: [f32; 2],
    pub corner: f32,
    pub shown: f32,
    pub tint: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Skin {
    pub panel: Option<Nine>,
    pub widget: Option<Nine>,
    pub lit: Option<Nine>,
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
    pub inset: [f32; 4],
    pub paint: Paint,
    pub skin: Skin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub size: [f32; 2],
    pub density: f32,
    pub finger: bool,
    pub zoom: f32,
    pub inset: [f32; 4],
    pub widest: f32,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            panel: [18, 22, 30, 235],
            edge: [70, 80, 98, 255],
            widget: [38, 45, 58, 255],
            lit: [62, 74, 96, 255],
            accent: [232, 158, 62, 255],
            danger: [222, 84, 78, 255],
            text: [236, 240, 246, 255],
            faint: [150, 160, 176, 255],
            shade: [0, 0, 0, 150],
        }
    }
}

impl Paint {
    pub fn light() -> Self {
        Self {
            panel: [246, 247, 250, 250],
            edge: [190, 196, 208, 255],
            widget: [226, 230, 238, 255],
            lit: [204, 212, 226, 255],
            accent: [196, 104, 18, 255],
            danger: [190, 44, 40, 255],
            text: [24, 28, 36, 255],
            faint: [92, 100, 116, 255],
            shade: [20, 24, 32, 110],
        }
    }

    pub fn contrast() -> Self {
        Self {
            panel: [0, 0, 0, 255],
            edge: [255; 4],
            widget: [24, 24, 24, 255],
            lit: [0, 70, 150, 255],
            accent: [255, 214, 0, 255],
            danger: [255, 96, 96, 255],
            text: [255; 4],
            faint: [214, 214, 214, 255],
            shade: [0, 0, 0, 210],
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
            inset: [0.0; 4],
            paint: Paint::default(),
            skin: Skin::default(),
        }
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            size: [1920.0, 1080.0],
            density: 1.0,
            finger: false,
            zoom: 1.0,
            inset: [0.0; 4],
            widest: 0.0,
        }
    }
}

impl Screen {
    #[cfg(feature = "window")]
    pub fn of(window: &thrust_platform::Window, finger: bool) -> Self {
        let size = window.size().map(|side| side as f32);
        let [left, top, width, height] = window.safe_area().map(|side| side as f32);
        Self {
            size,
            density: window.scale() as f32,
            finger,
            inset: [
                left,
                top,
                (size[0] - left - width).max(0.0),
                (size[1] - top - height).max(0.0),
            ],
            ..Self::default()
        }
    }
}

impl Look {
    pub fn for_size(size: [f32; 2]) -> Self {
        Self::for_screen(&Screen {
            size,
            ..Screen::default()
        })
    }

    pub fn for_screen(screen: &Screen) -> Self {
        let [width, height] = screen.size;
        let mut scale = (height / 1080.0).min(width / 1280.0).max(0.5);
        if screen.finger {
            let most = (width.min(height) / LEAST_SIDE).max(0.5);
            scale = scale.max(screen.density.min(most));
        }
        let mut inset = screen.inset;
        if screen.widest > 0.0 {
            let (room, tall) = (width - inset[0] - inset[2], height - inset[1] - inset[3]);
            let spare = (room - tall * screen.widest).max(0.0) * 0.5;
            inset[0] += spare;
            inset[2] += spare;
        }
        Self {
            scale: scale * screen.zoom,
            inset,
            ..Self::default()
        }
    }

    pub fn px(&self, value: f32) -> f32 {
        (value * self.scale).round()
    }

    pub(crate) fn safe(&self, [width, height]: [f32; 2]) -> Rect {
        let [left, top, right, bottom] = self.inset;
        [
            left,
            top,
            (width - left - right).max(0.0),
            (height - top - bottom).max(0.0),
        ]
    }
}

pub(crate) fn mix(from: Color, to: Color, part: f32) -> Color {
    if part <= 0.0 || from == to {
        return from;
    }
    std::array::from_fn(|channel| {
        let [from, to] = [from[channel], to[channel]].map(f32::from);
        (from + (to - from) * part.min(1.0)).round() as u8
    })
}

pub(crate) fn faded(color: Color, part: f32) -> Color {
    let [red, green, blue, alpha] = color;
    [red, green, blue, (f32::from(alpha) * part) as u8]
}
