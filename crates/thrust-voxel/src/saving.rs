use crate::chunk::{COUNT, Chunk, Grain};
use crate::soil::Soil;
use std::collections::HashMap;
use std::sync::Arc;
use thrust_core::math::IVec3;
use thrust_core::{Error, Result};

const MAGIC: [u8; 4] = *b"TSO1";
const LONGEST: usize = 256;

fn broken() -> Error {
    Error::new("voxel.save", "the changes of the ground cannot be read")
}

fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N]> {
    let (head, rest) = bytes.split_first_chunk().ok_or_else(broken)?;
    *bytes = rest;
    Ok(*head)
}

fn pack(chunk: &[Grain], out: &mut Vec<u8>) {
    for lane in [|grain: &Grain| grain.depth as u8, |grain: &Grain| grain.kind] {
        let mut at = 0;
        while at < COUNT {
            let value = lane(&chunk[at]);
            let same = chunk[at..].iter().take(LONGEST);
            let length = same.take_while(|grain| lane(grain) == value).count();
            out.extend([(length - 1) as u8, value]);
            at += length;
        }
    }
}

fn unpack(bytes: &mut &[u8]) -> Result<Chunk> {
    let mut chunk = vec![Grain::default(); COUNT].into_boxed_slice();
    for lane in [
        |grain: &mut Grain, value: u8| grain.depth = (value as i8).max(-127),
        |grain: &mut Grain, value: u8| grain.kind = value,
    ] {
        let mut at = 0;
        while at < COUNT {
            let [length, value] = take(bytes)?;
            let to = at + usize::from(length) + 1;
            let part = chunk.get_mut(at..to).ok_or_else(broken)?;
            part.iter_mut().for_each(|grain| lane(grain, value));
            at = to;
        }
    }
    Ok(chunk)
}

impl Soil {
    pub fn save(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.desc.size.to_le_bytes());
        out.extend((self.changed.len() as u32).to_le_bytes());
        let mut chunks: Vec<_> = self.changed.iter().collect();
        chunks.sort_unstable_by_key(|(key, _)| key.to_array());
        for (key, chunk) in chunks {
            out.extend(key.to_array().into_iter().flat_map(i32::to_le_bytes));
            pack(chunk, &mut out);
        }
        out
    }

    pub fn load(&mut self, mut bytes: &[u8]) -> Result<()> {
        let bytes = &mut bytes;
        if take(bytes)? != MAGIC || f32::from_le_bytes(take(bytes)?) != self.desc.size {
            return Err(broken());
        }
        let count = u32::from_le_bytes(take(bytes)?) as usize;
        if count > self.desc.most_changed {
            return Err(Error::new("voxel.full", "the save has too many changed chunks"));
        }
        let mut changed = HashMap::new();
        for _ in 0..count {
            let mut key = [0; 3];
            for part in &mut key {
                *part = i32::from_le_bytes(take(bytes)?);
            }
            changed.insert(IVec3::from_array(key), Arc::new(unpack(bytes)?));
        }
        if !bytes.is_empty() {
            return Err(broken());
        }
        self.changed = changed;
        self.renew_all();
        Ok(())
    }
}
