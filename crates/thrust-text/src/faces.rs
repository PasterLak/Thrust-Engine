use harfrust::{Font, GlyphId, ShaperFont};
use thrust_core::{Error, Result};

const HEAD: usize = 12;
const RECORD: usize = 16;
const NEEDED: [&[u8; 4]; 19] = [
    b"head", b"hhea", b"hmtx", b"maxp", b"cmap", b"OS/2", b"GDEF", b"GSUB", b"GPOS", b"BASE", b"kern",
    b"kerx", b"morx", b"mort", b"ankr", b"trak", b"feat", b"fvar", b"avar",
];

pub(crate) struct Face {
    font: Font,
    pub em: f32,
    pub bytes: usize,
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    let part = bytes.get(at..at + 4)?.first_chunk()?;
    Some(u32::from_be_bytes(*part) as usize)
}

fn half(bytes: &[u8], at: usize) -> Option<usize> {
    let part = bytes.get(at..at + 2)?.first_chunk()?;
    Some(u16::from_be_bytes(*part) as usize)
}

fn tables(bytes: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let start = if bytes.starts_with(b"ttcf") {
        word(bytes, HEAD)?
    } else {
        0
    };
    let count = half(bytes, start + 4)?;
    let records = (0..count).map(|index| {
        let at = start + HEAD + index * RECORD;
        let from = word(bytes, at + 8)?;
        let until = from.checked_add(word(bytes, at + 12)?)?;
        Some((bytes.get(at..at + 4)?, bytes.get(from..until)?))
    });
    records.collect()
}

fn lean(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut kept = tables(bytes)?;
    let places_marks = kept.iter().any(|(tag, _)| *tag == b"GPOS");
    kept.retain(|(tag, _)| !places_marks || NEEDED.iter().any(|needed| *tag == needed.as_slice()));
    let mut made = vec![0, 1, 0, 0];
    made.extend((kept.len() as u16).to_be_bytes());
    made.extend([0; 6]);
    let mut from = HEAD + kept.len() * RECORD;
    for (tag, table) in &kept {
        made.extend(*tag);
        made.extend([0; 4]);
        made.extend((from as u32).to_be_bytes());
        made.extend((table.len() as u32).to_be_bytes());
        from += table.len().next_multiple_of(4);
    }
    for (_, table) in &kept {
        made.extend(*table);
        made.resize(made.len().next_multiple_of(4), 0);
    }
    Some(made)
}

impl Face {
    pub fn new(bytes: &[u8]) -> Result<Self> {
        let broken = || Error::new("text.font", "not a font".to_owned());
        let own = lean(bytes).ok_or_else(broken)?;
        let head = tables(&own).and_then(|tables| {
            let (_, head) = tables.into_iter().find(|(tag, _)| *tag == b"head")?;
            half(head, 18)
        });
        let em = head.filter(|em| *em > 0).ok_or_else(broken)? as f32;
        let bytes = own.len();
        let font = Font::new(own, 0).ok_or_else(broken)?;
        Ok(Self { font, em, bytes })
    }

    pub fn shaper(&self) -> ShaperFont<'_, '_> {
        ShaperFont::new(&self.font)
    }

    pub fn has(&self, letter: char) -> bool {
        let found = self.shaper().nominal_glyph(u32::from(letter));
        found.is_some_and(|glyph| glyph != GlyphId::NOTDEF)
    }
}
