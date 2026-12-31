use fontdue::{Font, FontSettings, Metrics};
use std::sync::Mutex;
use thrust_core::{Error, QuickMap, Result};
use thrust_text::{Line, Setter, TAB_SPACES, is_hidden, is_simple};

const LETTER_BYTES: usize = 1 << 18;

pub struct Picture {
    size: [u32; 2],
    pixels: Vec<[u8; 4]>,
}

impl Picture {
    pub fn new(size: [u32; 2], rgba: &[u8]) -> Self {
        Self {
            size,
            pixels: rgba.as_chunks::<4>().0.to_vec(),
        }
    }

    pub fn scaled(&self, size: [u32; 2]) -> Self {
        let place = |index: u32| {
            let u = ((index % size[0]) as f32 + 0.5) / size[0] as f32;
            let v = ((index / size[0]) as f32 + 0.5) / size[1] as f32;
            self.sample(u, v).map(|part| (part + 0.5) as u8)
        };
        Self {
            size,
            pixels: (0..size[0] * size[1]).map(place).collect(),
        }
    }

    fn pixel(&self, x: i32, y: i32) -> [f32; 4] {
        let x = x.clamp(0, self.size[0] as i32 - 1) as usize;
        let y = y.clamp(0, self.size[1] as i32 - 1) as usize;
        self.pixels
            .get(y * self.size[0] as usize + x)
            .map_or([0.0; 4], |pixel| pixel.map(f32::from))
    }

    fn weighted(&self, x: i32, y: i32) -> [f32; 4] {
        let [red, green, blue, alpha] = self.pixel(x, y);
        [red * alpha, green * alpha, blue * alpha, alpha]
    }

    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u * self.size[0] as f32 - 0.5, v * self.size[1] as f32 - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let mix = |a: [f32; 4], b: [f32; 4], share: f32| -> [f32; 4] {
            std::array::from_fn(|index| a[index] + (b[index] - a[index]) * share)
        };
        let row = |y: i32| {
            mix(
                self.weighted(left as i32, y),
                self.weighted(left as i32 + 1, y),
                x - left,
            )
        };
        let [red, green, blue, alpha] = mix(row(top as i32), row(top as i32 + 1), y - top);
        let share = 1.0 / alpha.max(1e-6);
        [red * share, green * share, blue * share, alpha]
    }
}

fn load_font(bytes: &[u8]) -> Result<Font> {
    Font::from_bytes(bytes, FontSettings::default())
        .map_err(|error| Error::new("render.font", error.to_string()))
}

pub struct Canvas {
    fonts: Vec<Font>,
    pub face: usize,
    pub size: [u32; 2],
    pub corner: Option<[u32; 2]>,
    pixels: Vec<u32>,
    rows: [usize; 2],
    columns: [i32; 2],
    letters: Letters,
    setter: Mutex<Setter>,
}

#[derive(Default)]
struct Letters {
    known: QuickMap<(usize, u16, u32), (Metrics, usize)>,
    coverage: Vec<u8>,
}

impl Canvas {
    pub fn new(font: &[u8], size: [u32; 2]) -> Result<Self> {
        let mut canvas = Self::blank(size);
        canvas.add_font(font)?;
        Ok(canvas)
    }

    pub fn blank(size: [u32; 2]) -> Self {
        Self {
            fonts: Vec::new(),
            face: 0,
            size,
            corner: None,
            pixels: vec![0; size[0] as usize * size[1] as usize],
            rows: [0, size[1] as usize],
            columns: [0, size[0] as i32],
            letters: Letters::default(),
            setter: Mutex::default(),
        }
    }

    pub fn limit_rows(&mut self, rows: Option<[u32; 2]>) {
        let [first, last] = rows.unwrap_or([0, self.size[1]]);
        let last = last.min(self.size[1]) as usize;
        self.rows = [(first as usize).min(last), last];
    }

    pub(crate) fn limit(&mut self, area: Option<[f32; 4]>) {
        let whole = [0.0, 0.0, self.size[0] as f32, self.size[1] as f32];
        let [x, y, width, height] = area.unwrap_or(whole);
        let side = |low: f32, size: f32, most: u32| {
            [low, low + size].map(|side| side.round().clamp(0.0, most as f32) as u32)
        };
        self.columns = side(x, width, self.size[0]).map(|side| side as i32);
        self.limit_rows(Some(side(y, height, self.size[1])));
    }

    pub fn clear(&mut self, color: [u8; 4]) {
        let row = self.size[0] as usize;
        let [first, last] = self.rows;
        self.pixels[first * row..last * row].fill(u32::from_le_bytes(color));
    }

    pub fn fill(&mut self, [x, y, width, height]: [i32; 4], color: [u8; 4]) {
        for row in y..y + height {
            for column in x..x + width {
                self.blend(column, row, color, f32::from(color[3]) / 255.0);
            }
        }
    }

    pub fn paint(&mut self, [x, y, width, height]: [u32; 4], color: impl Fn(u32, u32) -> [u8; 4]) {
        let right = (x + width).min(self.size[0]);
        for row in y..(y + height).min(self.size[1]) {
            for column in x..right {
                let index = row as usize * self.size[0] as usize + column as usize;
                self.pixels[index] = u32::from_le_bytes(color(column - x, row - y));
            }
        }
    }

    pub fn round(&mut self, place: [f32; 4], radius: f32, color: [u8; 4]) {
        self.cover(place, [radius, f32::INFINITY], color);
    }

    pub fn ring(&mut self, place: [f32; 4], radius: f32, border: f32, color: [u8; 4]) {
        self.cover(place, [radius, border], color);
    }

    fn cover(&mut self, [left, top, width, height]: [f32; 4], [radius, border]: [f32; 2], color: [u8; 4]) {
        let half = [width * 0.5, height * 0.5];
        let middle = [left + half[0], top + half[1]];
        let radius = radius.clamp(0.0, half[0].min(half[1]).max(0.0));
        let solid = u32::from_le_bytes(color);
        let strength = f32::from(color[3]) / 255.0;
        let span = |low: f32, size: f32, limit: u32| {
            let first = low.floor().max(0.0) as i32;
            first..((low + size).ceil() as i32).min(limit as i32)
        };
        let [near, far] = self.columns;
        let columns = span(left, width, self.size[0]);
        let columns = columns.start.max(near)..columns.end.min(far);
        let lines = span(top, height, self.size[1]);
        let [first, last] = self.rows.map(|row| row as i32);
        for y in lines.start.max(first)..lines.end.min(last) {
            let down = (y as f32 + 0.5 - middle[1]).abs() - half[1] + radius;
            let inset = if down > 0.0 { radius + 0.5 } else { 0.5 };
            let inner =
                ((left + inset).ceil() as i32).max(near)..((left + width - inset).floor() as i32).min(far);
            let whole = border.is_infinite() && color[3] == 255 && inner.len() > 8 && down <= radius - 0.5;
            if whole {
                let start = y as usize * self.size[0] as usize;
                self.pixels[start + inner.start as usize..start + inner.end as usize].fill(solid);
            }
            for x in columns.clone() {
                if whole && inner.contains(&x) {
                    continue;
                }
                let across = (x as f32 + 0.5 - middle[0]).abs() - half[0] + radius;
                let outside = across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - radius;
                let hollow = (0.5 - outside - border).clamp(0.0, 1.0);
                let share = (0.5 - outside).clamp(0.0, 1.0) - hollow;
                if share >= 1.0 && color[3] == 255 {
                    self.pixels[y as usize * self.size[0] as usize + x as usize] = solid;
                } else if share > 0.0 {
                    self.blend(x, y, color, share * strength);
                }
            }
        }
    }

    pub fn copy(&mut self, pixels: &[u32], [width, height]: [u32; 2], [x, y]: [i32; 2]) {
        let left = x.clamp(0, self.size[0] as i32);
        let right = (x + width as i32).clamp(left, self.size[0] as i32);
        if left >= right {
            return;
        }
        let [first, last] = self.rows.map(|row| row as i32);
        for row in y.max(first)..(y + height as i32).min(last) {
            let from = ((row - y) as u32 * width) as usize;
            let to = row as usize * self.size[0] as usize;
            let own = &pixels[from + (left - x) as usize..from + (right - x) as usize];
            self.pixels[to + left as usize..to + right as usize].copy_from_slice(own);
        }
    }

    pub fn picture(&mut self, picture: &Picture, [x, y, width, height]: [i32; 4], opacity: f32) {
        let exact = picture.size == [width.max(0) as u32, height.max(0) as u32];
        for row in y.max(0)..(y + height).min(self.size[1] as i32) {
            for column in x.max(0)..(x + width).min(self.size[0] as i32) {
                let color = if exact {
                    picture.pixel(column - x, row - y)
                } else {
                    let u = ((column - x) as f32 + 0.5) / width as f32;
                    let v = ((row - y) as f32 + 0.5) / height as f32;
                    picture.sample(u, v)
                };
                let alpha = color[3] / 255.0 * opacity;
                if alpha > 0.002 {
                    self.blend(column, row, color.map(|part| (part + 0.5) as u8), alpha);
                }
            }
        }
    }

    pub fn add_font(&mut self, font: &[u8]) -> Result<()> {
        let loaded = load_font(font)?;
        if let Ok(setter) = self.setter.get_mut() {
            setter.add_font(font)?;
        }
        self.fonts.push(loaded);
        Ok(())
    }

    fn font(&self, letter: char) -> usize {
        let has = |index: &usize| self.fonts[*index].lookup_glyph_index(letter) != 0;
        (self.face..self.fonts.len())
            .chain(0..self.fonts.len())
            .find(has)
            .unwrap_or(0)
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn width(&self, text: &str, size: f32) -> f32 {
        if self.fonts.is_empty() {
            return 0.0;
        }
        if let Some(line) = self.line(text) {
            return line.width * size;
        }
        text.chars().map(|letter| self.advance(letter, size)).sum()
    }

    fn advance(&self, letter: char, size: f32) -> f32 {
        match letter {
            '\t' => self.advance(' ', size) * TAB_SPACES,
            hidden if is_hidden(hidden) => 0.0,
            _ => self.fonts[self.font(letter)].metrics(letter, size).advance_width,
        }
    }

    fn line(&self, text: &str) -> Option<Line> {
        if is_simple(text) {
            return None;
        }
        self.setter.lock().ok()?.line(self.face, text).ok()
    }

    pub fn text(&mut self, text: &str, [mut x, baseline]: [f32; 2], size: f32, color: [u8; 4]) {
        if self.fonts.is_empty() {
            return;
        }
        if let Some(line) = self.line(text) {
            for index in line.first..line.first + line.count {
                let sign = self.setter.get_mut().map(|setter| setter.sign(index));
                let sign = sign.unwrap_or_default();
                let place = [x + sign.place[0] * size, baseline + sign.place[1] * size];
                self.letter(usize::from(sign.font), sign.glyph, place, size, color);
            }
            return;
        }
        for letter in text.chars() {
            if is_hidden(letter) {
                x += self.advance(letter, size);
                continue;
            }
            let font = self.font(letter);
            let glyph = self.fonts[font].lookup_glyph_index(letter);
            x += self.letter(font, glyph, [x, baseline], size, color);
        }
    }

    fn letter(&mut self, font: usize, glyph: u16, [x, y]: [f32; 2], size: f32, color: [u8; 4]) -> f32 {
        let (metrics, first) = self.letters.get(&self.fonts, font, glyph, size);
        let left = x.round() as i32 + metrics.xmin;
        let top = y.round() as i32 - metrics.ymin - metrics.height as i32;
        let rows = self.rows.map(|row| row as i32);
        let seen = top < rows[1] && top + metrics.height as i32 > rows[0];
        let count = if seen { metrics.width * metrics.height } else { 0 };
        for index in 0..count {
            let amount = self.letters.coverage[first + index];
            if amount == 0 {
                continue;
            }
            let (column, row) = (index % metrics.width, index / metrics.width);
            let alpha = f32::from(amount) / 255.0 * f32::from(color[3]) / 255.0;
            self.blend(left + column as i32, top + row as i32, color, alpha);
        }
        metrics.advance_width
    }

    fn blend(&mut self, x: i32, y: i32, color: [u8; 4], alpha: f32) {
        let [first, last] = self.rows.map(|row| row as i32);
        let [near, far] = self.columns;
        if x < near || y < first || x >= far || y >= last {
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

impl Letters {
    fn get(&mut self, fonts: &[Font], font: usize, glyph: u16, size: f32) -> (Metrics, usize) {
        let key = (font, glyph, size.to_bits());
        if let Some(known) = self.known.get(&key) {
            return *known;
        }
        let (metrics, coverage) = fonts[font].rasterize_indexed(glyph, size);
        if self.coverage.len() + coverage.len() > LETTER_BYTES {
            self.known.clear();
            self.coverage.clear();
        }
        let first = self.coverage.len();
        self.coverage.extend_from_slice(&coverage);
        self.known.insert(key, (metrics, first));
        (metrics, first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Option<Canvas> {
        let font = thrust_platform::system_font()?;
        Canvas::new(&font, [200, 120]).ok()
    }

    fn draw(canvas: &mut Canvas) {
        canvas.clear([0; 4]);
        canvas.round([4.0, 6.0, 180.0, 100.0], 14.0, [20, 30, 40, 255]);
        canvas.round([10.3, 20.6, 60.5, 30.2], 5.0, [200, 30, 40, 128]);
        canvas.text("Rows 12", [20.0, 70.0], 24.0, [255; 4]);
    }

    #[test]
    fn a_few_rows_look_like_in_the_whole_picture() {
        let (Some(mut whole), Some(mut part)) = (canvas(), canvas()) else {
            return;
        };
        draw(&mut whole);
        draw(&mut part);
        part.pixels[40 * 200..80 * 200].fill(7);
        part.limit_rows(Some([40, 80]));
        draw(&mut part);
        assert!(whole.pixels == part.pixels);
    }

    #[test]
    fn clear_pixels_lend_no_color_to_a_scaled_picture() {
        let picture = Picture::new([2, 1], &[255, 0, 0, 255, 0, 255, 0, 0]);
        let larger = picture.scaled([8, 1]);
        let seen = larger.pixels.iter().filter(|pixel| pixel[3] > 0);
        assert!(seen.clone().count() > 4);
        assert!(
            seen.into_iter().all(|pixel| pixel[..3] == [255, 0, 0]),
            "{:?}",
            larger.pixels
        );
    }

    #[test]
    fn control_characters_draw_nothing() {
        let Some(mut canvas) = canvas() else { return };
        canvas.text("\r\n\t", [20.0, 70.0], 24.0, [255; 4]);
        assert!(canvas.pixels.iter().all(|pixel| *pixel == 0));
        assert_eq!(canvas.width("\r\t", 24.0), canvas.width("    ", 24.0));
    }

    #[test]
    fn copied_pixels_are_cut_at_the_edges() {
        let Some(mut canvas) = canvas() else { return };
        let whole: Vec<u32> = (0..12).collect();
        let [wide, tall] = canvas.size.map(|side| side as i32);
        for place in [[-1, -1], [wide - 2, tall - 1], [-9, 0], [wide, 0], [0, tall]] {
            canvas.copy(&whole, [4, 3], place);
        }
        let row = wide as usize;
        assert_eq!(canvas.pixels[..3], [5, 6, 7]);
        assert_eq!(canvas.pixels[row..row + 3], [9, 10, 11]);
        assert_eq!(canvas.pixels[canvas.pixels.len() - 2..], [0, 1]);
    }

    #[test]
    fn a_filled_box_has_round_corners_and_soft_edges() {
        let Some(mut canvas) = canvas() else { return };
        canvas.round([10.0, 10.0, 100.0, 60.0], 20.0, [255; 4]);
        let at = |x: usize, y: usize| canvas.pixels[y * 200 + x] >> 24;
        assert_eq!([at(11, 11), at(9, 40), at(110, 40)], [0; 3]);
        assert_eq!(
            [at(10, 40), at(109, 40), at(30, 10), at(60, 69), at(17, 17)],
            [255; 5]
        );
    }
}
