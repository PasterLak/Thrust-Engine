use std::ops::RangeInclusive;

const JOINED: [RangeInclusive<u32>; 13] = [
    0x0300..=0x036f,
    0x0483..=0x0489,
    0x0590..=0x109f,
    0x1100..=0x11ff,
    0x1700..=0x1cff,
    0x1dc0..=0x1dff,
    0x200c..=0x200f,
    0x202a..=0x202e,
    0x2066..=0x2069,
    0x20d0..=0x20ff,
    0xa800..=0xabff,
    0xfb1d..=0xfeff,
    0x10800..=0x1ffff,
];

pub fn is_simple(text: &str) -> bool {
    let joined = |letter: char| {
        let code = u32::from(letter);
        code >= *JOINED[0].start() && JOINED.iter().any(|range| range.contains(&code))
    };
    !text.chars().any(joined)
}
