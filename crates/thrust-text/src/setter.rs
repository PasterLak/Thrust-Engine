use crate::faces::Face;
use crate::{TAB_SPACES, is_hidden};
use harfrust::{Buffer, Direction, Script, ShapeOptions, shape, unicode};
use std::borrow::Cow;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::ops::Range;
use thrust_core::{Error, QuickHasher, QuickMap, Result};
use unicode_bidi::{Level, ParagraphBidiInfo};

const MOST_LINES: usize = 1024;
const MOST_SIGNS: usize = 1 << 15;
const LONGEST: usize = 1 << 14;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sign {
    pub font: u16,
    pub glyph: u16,
    pub letter: u32,
    pub place: [f32; 2],
    pub advance: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Line {
    pub first: usize,
    pub count: usize,
    pub width: f32,
    pub from_right: bool,
}

#[derive(Default)]
pub struct Setter {
    faces: Vec<Face>,
    buffer: Buffer,
    hasher: BuildHasherDefault<QuickHasher>,
    known: QuickMap<u64, Known>,
    signs: Vec<Sign>,
}

struct Known {
    text: Box<str>,
    font: usize,
    from_right: Option<bool>,
    line: Line,
}

struct Item {
    range: Range<usize>,
    face: usize,
    script: Script,
}

fn without_controls(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|byte| byte.is_ascii_control()) {
        return text.replace(|letter: char| letter.is_ascii_control(), " ").into();
    }
    text.into()
}

fn is_shared(script: Script) -> bool {
    [Script::COMMON, Script::INHERITED].contains(&script)
}

impl Setter {
    pub fn add_font(&mut self, bytes: &[u8]) -> Result<usize> {
        let face = Face::new(bytes)?;
        self.known.clear();
        self.signs.clear();
        self.faces.push(face);
        Ok(self.faces.len() - 1)
    }

    pub fn fonts(&self) -> usize {
        self.faces.len()
    }

    pub fn bytes(&self) -> usize {
        self.faces.iter().map(|face| face.bytes).sum()
    }

    pub fn sign(&self, index: usize) -> Sign {
        self.signs.get(index).copied().unwrap_or_default()
    }

    pub fn line(&mut self, font: usize, text: &str) -> Result<Line> {
        self.directed(font, text, None)
    }

    pub fn directed(&mut self, font: usize, text: &str, from_right: Option<bool>) -> Result<Line> {
        let key = self.hasher.hash_one((font, text, from_right));
        if let Some(known) = self.known.get(&key)
            && *known.text == *text
            && (known.font, known.from_right) == (font, from_right)
        {
            return Ok(known.line);
        }
        if text.is_empty() {
            return Ok(Line::default());
        }
        if self.faces.is_empty() {
            return Err(Error::new("text.font", "no font".to_owned()));
        }
        if text.len() > LONGEST {
            return Err(Error::new("text.line", format!("longer than {LONGEST} bytes")));
        }
        if self.known.len() >= MOST_LINES || self.signs.len() >= MOST_SIGNS {
            self.known.clear();
            self.signs.clear();
        }
        let line = self.set(font.min(self.faces.len() - 1), text, from_right)?;
        let known = Known {
            text: text.into(),
            font,
            from_right,
            line,
        };
        self.known.insert(key, known);
        Ok(line)
    }

    fn set(&mut self, font: usize, source: &str, from_right: Option<bool>) -> Result<Line> {
        let text = &*without_controls(source);
        let first = self.signs.len();
        let order = ParagraphBidiInfo::new(
            text,
            from_right.map(|right| if right { Level::rtl() } else { Level::ltr() }),
        );
        let (levels, runs) = order.visual_runs(0..text.len());
        let mut pen = 0.0;
        for run in runs {
            let from_right = levels[run.start].is_rtl();
            let mut items = self.items(font, text, run);
            if from_right {
                items.reverse();
            }
            for item in items {
                pen = self.shape([source, text], &item, from_right, pen)?;
            }
        }
        Ok(Line {
            first,
            count: self.signs.len() - first,
            width: pen,
            from_right: order.paragraph_level.is_rtl(),
        })
    }

    fn face(&self, letter: char, wanted: usize, before: Option<usize>) -> usize {
        let marks = is_shared(unicode::script(u32::from(letter)));
        let near = before.filter(|_| marks);
        let order = near.into_iter().chain(wanted..self.faces.len()).chain(0..wanted);
        let mut order = order.filter(|face| self.faces[*face].has(letter));
        order.next().or(before).unwrap_or(wanted)
    }

    fn items(&self, font: usize, text: &str, run: Range<usize>) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        for (index, letter) in text[run.clone()].char_indices() {
            let start = run.start + index;
            let end = start + letter.len_utf8();
            let script = unicode::script(u32::from(letter));
            let face = self.face(letter, font, items.last().map(|item| item.face));
            if let Some(last) = items.last_mut()
                && last.face == face
                && (last.script == script || is_shared(script) || is_shared(last.script))
            {
                last.range.end = end;
                if is_shared(last.script) {
                    last.script = script;
                }
                continue;
            }
            items.push(Item {
                range: start..end,
                face,
                script,
            });
        }
        items
    }

    fn shape(
        &mut self,
        [source, text]: [&str; 2],
        item: &Item,
        from_right: bool,
        mut pen: f32,
    ) -> Result<f32> {
        let face = &self.faces[item.face];
        let buffer = &mut self.buffer;
        buffer.reset();
        buffer.set_pre_context(&text[..item.range.start]);
        buffer.push_str(&text[item.range.clone()]);
        buffer.set_post_context(&text[item.range.end..]);
        buffer.set_direction(if from_right {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        buffer.set_script(Some(item.script));
        shape(&face.shaper(), buffer, ShapeOptions::default())
            .map_err(|error| Error::new("text.shape", format!("{error:?}")))?;
        for (info, place) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let mut advance = place.x_advance as f32 / face.em;
            let letter = info.cluster as usize + item.range.start;
            match source[letter..].chars().next() {
                Some('\t') => advance *= TAB_SPACES,
                Some(hidden) if is_hidden(hidden) => continue,
                _ => {}
            }
            self.signs.push(Sign {
                font: item.face as u16,
                glyph: info.glyph_id as u16,
                letter: letter as u32,
                place: [
                    pen + place.x_offset as f32 / face.em,
                    -(place.y_offset as f32) / face.em,
                ],
                advance,
            });
            pen += advance;
        }
        Ok(pen)
    }
}
