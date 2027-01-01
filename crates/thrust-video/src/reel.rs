use std::ops::Range;
use std::sync::Arc;
use thrust_core::{Error, Result};

const HEADER: usize = 32;
const PACKET: usize = 12;
const SEQUENCE: u8 = 1;
const LARGEST: u32 = 4096;

#[derive(Clone, Debug)]
struct Packet {
    bytes: Range<usize>,
    begins: bool,
}

#[derive(Clone, Debug)]
pub struct Reel {
    bytes: Arc<[u8]>,
    packets: Vec<Packet>,
    size: [u32; 2],
    rate: f64,
}

fn number(bytes: &[u8]) -> Option<u32> {
    bytes.first_chunk::<4>().map(|bytes| u32::from_le_bytes(*bytes))
}

fn begins(mut packet: &[u8]) -> bool {
    while let Some((head, rest)) = packet.split_first() {
        if head >> 3 & 15 == SEQUENCE {
            return true;
        }
        let mut rest = rest.get(usize::from(head >> 2 & 1)..).unwrap_or(&[]);
        if head >> 1 & 1 == 0 {
            return false;
        }
        let mut size = 0;
        for shift in (0..56).step_by(7) {
            let Some((byte, after)) = rest.split_first() else {
                return false;
            };
            size |= usize::from(byte & 127) << shift;
            rest = after;
            if byte & 128 == 0 {
                break;
            }
        }
        packet = rest.get(size..).unwrap_or(&[]);
    }
    false
}

impl Reel {
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Result<Self> {
        let bytes = bytes.into();
        let broken = |reason: &str| Error::new("video.file", reason.to_owned());
        if bytes.len() < HEADER || &bytes[..4] != b"DKIF" || &bytes[8..12] != b"AV01" {
            return Err(broken("not an IVF file with AV1 pictures"));
        }
        let size = [12, 14].map(|at| u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]])));
        let [above, below] = [16, 20].map(|at| number(&bytes[at..]).unwrap_or(0));
        if size.contains(&0) || size.iter().any(|side| *side > LARGEST) || above == 0 || below == 0 {
            return Err(broken("a picture size or rate that cannot be"));
        }
        let mut packets = Vec::new();
        let mut at = HEADER;
        while at < bytes.len() {
            let length = number(&bytes[at..]).ok_or_else(|| broken("cut short"))? as usize;
            let from = at + PACKET;
            let packet = bytes
                .get(from..from + length)
                .ok_or_else(|| broken("cut short"))?;
            packets.push(Packet {
                begins: begins(packet),
                bytes: from..from + length,
            });
            at = from + length;
        }
        if !packets.first().is_some_and(|packet| packet.begins) {
            return Err(broken("no picture to begin with"));
        }
        Ok(Self {
            bytes,
            packets,
            size,
            rate: f64::from(above) / f64::from(below),
        })
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn frames(&self) -> usize {
        self.packets.len()
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate
    }

    pub(crate) fn packet(&self, index: usize) -> &[u8] {
        &self.bytes[self.packets[index].bytes.clone()]
    }

    pub(crate) fn begin(&self, frame: usize) -> usize {
        let before = self.packets[..=frame].iter();
        before
            .rev()
            .position(|packet| packet.begins)
            .map_or(0, |back| frame - back)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_files_are_refused() {
        let good = include_bytes!("../tests/count.ivf");
        assert_eq!(Reel::new(&good[..]).unwrap().size(), [128, 64]);
        for bytes in [&good[..20], &good[..HEADER], &good[..good.len() - 3], b"RIFF"] {
            assert!(Reel::new(bytes).is_err());
        }
        let mut other = good.to_vec();
        other[16..20].fill(0);
        assert!(Reel::new(other).is_err());
        thrust_counting::harm(good, 5000, 1 << 24, |bytes| {
            let _ = Reel::new(bytes);
        });
    }
}
