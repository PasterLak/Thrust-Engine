use crate::widgets::ink;
use crate::{Color, Paint};

pub const READABLE: f32 = 4.5;
const SEEN: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weak {
    pub front: &'static str,
    pub back: &'static str,
    pub ratio: f32,
    pub least: f32,
}

fn light(color: [f32; 3]) -> f32 {
    let [red, green, blue] = color.map(|part| {
        let part = part / 255.0;
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    red * 0.2126 + green * 0.7152 + blue * 0.0722
}

fn over(color: Color, behind: f32) -> [f32; 3] {
    let share = f32::from(color[3]) / 255.0;
    [0, 1, 2].map(|part| f32::from(color[part]) * share + behind * (1.0 - share))
}

pub(crate) fn brightness(color: Color) -> f32 {
    light(over(color, 0.0))
}

pub fn contrast(front: Color, back: Color) -> f32 {
    let between = |behind: f32| {
        let (front, back) = (light(over(front, behind)), light(over(back, behind)));
        (front.max(back) + 0.05) / (front.min(back) + 0.05)
    };
    between(0.0).min(between(255.0))
}

impl Paint {
    pub fn weak(&self, letters: f32) -> Vec<Weak> {
        let marks = SEEN.min(letters);
        let pairs = [
            ("text", self.text, "panel", self.panel, letters),
            ("text", self.text, "widget", self.widget, letters),
            ("text", self.text, "lit", self.lit, letters),
            ("faint", self.faint, "panel", self.panel, letters),
            ("faint", self.faint, "widget", self.widget, letters),
            ("label", ink(self.accent), "accent", self.accent, letters),
            ("label", ink(self.danger), "danger", self.danger, letters),
            ("accent", self.accent, "panel", self.panel, marks),
            ("accent", self.accent, "widget", self.widget, marks),
            ("danger", self.danger, "panel", self.panel, marks),
        ];
        let weak = pairs.into_iter().map(|(front, ink, back, under, least)| Weak {
            front,
            back,
            ratio: contrast(ink, under),
            least,
        });
        weak.filter(|weak| weak.ratio < weak.least).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_follows_the_known_scale() {
        let (black, white, grey) = ([0, 0, 0, 255], [255; 4], [119, 119, 119, 255]);
        assert!((contrast(black, white) - 21.0).abs() < 1e-3);
        assert!((contrast(grey, white) - 4.48).abs() < 0.01);
        assert_eq!(contrast(white, white), 1.0);
        assert!(contrast(white, [0, 0, 0, 128]) < contrast(white, black));
    }

    #[test]
    fn weak_colours_are_named_and_the_strong_paint_has_none() {
        assert_eq!(Paint::contrast().weak(6.0), []);
        let names = |paint: Paint| -> Vec<_> {
            let weak = paint.weak(READABLE).into_iter();
            weak.map(|weak| (weak.front, weak.back)).collect()
        };
        assert_eq!(names(Paint::default()), []);
        assert_eq!(names(Paint::light()), []);
        let pale = Paint {
            faint: [70, 75, 84, 255],
            ..Paint::default()
        };
        assert_eq!(names(pale)[..2], [("faint", "panel"), ("faint", "widget")]);
    }
}
