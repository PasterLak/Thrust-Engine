use crate::Pen;
use crate::memory::mark;
use thrust_core::QuickMap;
use thrust_text::{cut, next_line, reads_from_right};

const MOST: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub start: u32,
    pub end: u32,
    pub next: u32,
    pub from_right: bool,
}

struct Kept<T> {
    value: T,
    frame: u32,
}

#[derive(Default)]
pub(crate) struct Texts {
    widths: QuickMap<u64, Kept<f32>>,
    cuts: QuickMap<u64, Kept<u32>>,
    rows: QuickMap<u64, Kept<Vec<Row>>>,
    pub buffer: String,
}

fn kept<T>(map: &mut QuickMap<u64, Kept<T>>, key: u64, frame: u32, make: impl FnOnce() -> T) -> &T {
    if map.len() >= MOST && !map.contains_key(&key) {
        map.clear();
    }
    let kept = map.entry(key).or_insert_with(|| Kept { value: make(), frame });
    kept.frame = frame;
    &kept.value
}

impl Texts {
    pub fn width(&mut self, pen: &mut dyn Pen, text: &str, size: f32, frame: u32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let key = mark(u64::from(size.to_bits()), text);
        *kept(&mut self.widths, key, frame, || pen.width(text, size))
    }

    pub fn shorten(&mut self, pen: &mut dyn Pen, text: &str, size: f32, room: f32, frame: u32) -> bool {
        let key = mark(u64::from(size.to_bits()) << 32 | u64::from(room.to_bits()), text);
        let buffer = &mut self.buffer;
        let end = *kept(&mut self.cuts, key, frame, || {
            let mut wide = |part: &str| {
                put(buffer, part);
                pen.width(buffer, size)
            };
            let end = cut(text, room, &mut wide);
            if wide(&text[..end]) <= room {
                end as u32
            } else {
                u32::MAX
            }
        });
        if end == u32::MAX {
            return false;
        }
        put(&mut self.buffer, &text[..end as usize]);
        true
    }

    pub fn rows(&mut self, pen: &mut dyn Pen, text: &str, size: f32, room: f32, frame: u32) -> &[Row] {
        let key = mark(u64::from(size.to_bits()) << 32 | u64::from(room.to_bits()), text);
        kept(&mut self.rows, key, frame, || wrap(pen, text, size, room))
    }

    pub fn sweep(&mut self, frame: u32) {
        let recent = |seen: u32| frame.wrapping_sub(seen) <= 1;
        self.widths.retain(|_, kept| recent(kept.frame));
        self.cuts.retain(|_, kept| recent(kept.frame));
        self.rows.retain(|_, kept| recent(kept.frame));
    }
}

fn put(buffer: &mut String, part: &str) {
    buffer.clear();
    buffer.push_str(part);
    buffer.push('…');
}

fn wrap(pen: &mut dyn Pen, text: &str, size: f32, room: f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let from_right = reads_from_right(line);
        let mut at = 0;
        loop {
            let (shown, next) = next_line(&line[at..], room, |part| pen.width(part, size));
            rows.push(Row {
                start: (start + at) as u32,
                end: (start + at + shown) as u32,
                next: (start + at + next) as u32,
                from_right,
            });
            at += next;
            if at >= line.len() {
                break;
            }
        }
        start += line.len() + 1;
    }
    rows
}
