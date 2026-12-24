use fontdue::{Font, FontSettings};
use thrust_core::{Error, Result};

pub struct Canvas {
    font: Font,
    pub size: [u32; 2],
    pub(crate) pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(font: &[u8], size: [u32; 2]) -> Result<Self> {
        let font = Font::from_bytes(font, FontSettings::default())
            .map_err(|error| Error::new("render.font", error.to_string()))?;
        Ok(Self {
            font,
            size,
            pixels: vec![0; size[0] as usize * size[1] as usize],
        })
    }

    pub fn clear(&mut self, color: [u8; 4]) {
        self.pixels.fill(u32::from_le_bytes(color));
    }

    pub fn fill(&mut self, [x, y, width, height]: [i32; 4], color: [u8; 4]) {
        for row in y..y + height {
            for column in x..x + width {
                self.blend(column, row, color, f32::from(color[3]) / 255.0);
            }
        }
    }

    pub fn round(&mut self, [left, top, width, height]: [f32; 4], radius: f32, color: [u8; 4]) {
        let half = [width * 0.5, height * 0.5];
        let middle = [left + half[0], top + half[1]];
        let radius = radius.clamp(0.0, half[0].min(half[1]).max(0.0));
        let solid = u32::from_le_bytes(color);
        let strength = f32::from(color[3]) / 255.0;
        let span = |low: f32, size: f32, limit: u32| {
            let first = low.floor().max(0.0) as i32;
            first..((low + size).ceil() as i32).min(limit as i32)
        };
        let columns = span(left, width, self.size[0]);
        for y in span(top, height, self.size[1]) {
            let down = (y as f32 + 0.5 - middle[1]).abs() - half[1] + radius;
            for x in columns.clone() {
                let across = (x as f32 + 0.5 - middle[0]).abs() - half[0] + radius;
                let outside = across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - radius;
                let share = (0.5 - outside).clamp(0.0, 1.0);
                if share >= 1.0 && color[3] == 255 {
                    self.pixels[y as usize * self.size[0] as usize + x as usize] = solid;
                } else if share > 0.0 {
                    self.blend(x, y, color, share * strength);
                }
            }
        }
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn width(&self, text: &str, size: f32) -> f32 {
        text.chars()
            .map(|letter| self.font.metrics(letter, size).advance_width)
            .sum()
    }

    pub fn text(&mut self, text: &str, [mut x, baseline]: [f32; 2], size: f32, color: [u8; 4]) {
        for letter in text.chars() {
            let (metrics, coverage) = self.font.rasterize(letter, size);
            let left = x.round() as i32 + metrics.xmin;
            let top = baseline.round() as i32 - metrics.ymin - metrics.height as i32;
            for (index, amount) in coverage.iter().enumerate().filter(|(_, amount)| **amount > 0) {
                let (column, row) = (index % metrics.width, index / metrics.width);
                let alpha = f32::from(*amount) / 255.0 * f32::from(color[3]) / 255.0;
                self.blend(left + column as i32, top + row as i32, color, alpha);
            }
            x += metrics.advance_width;
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: [u8; 4], alpha: f32) {
        if x < 0 || y < 0 || x >= self.size[0] as i32 || y >= self.size[1] as i32 {
            return;
        }
        let pixel = &mut self.pixels[y as usize * self.size[0] as usize + x as usize];
        let under = pixel.to_le_bytes();
        let kept = f32::from(under[3]) / 255.0 * (1.0 - alpha);
        let total = alpha + kept;
        let mut result = [0; 4];
        for channel in 0..3 {
            let sum = f32::from(color[channel]) * alpha + f32::from(under[channel]) * kept;
            result[channel] = (sum / total.max(1e-6)) as u8;
        }
        result[3] = (total * 255.0) as u8;
        *pixel = u32::from_le_bytes(result);
    }
}
