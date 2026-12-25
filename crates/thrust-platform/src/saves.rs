#[cfg_attr(target_family = "wasm", path = "saves/web.rs")]
#[cfg_attr(not(target_family = "wasm"), path = "saves/folder.rs")]
mod store;

use std::sync::Arc;
#[cfg(not(target_family = "wasm"))]
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::Store;
#[cfg(not(target_family = "wasm"))]
pub(crate) use store::home;
use thrust_core::Fnv;
use thrust_core::{Error, Result};

const MARK: [u8; 8] = *b"THRSAVE1";
const HEAD: usize = 48;
const MOST_INFO: usize = 1 << 20;
const MOST_BODY: u64 = (1 << 40) - 1;
const MOST_NAME: usize = 48;

pub type Upgrade = fn(Vec<u8>) -> Result<Vec<u8>>;

#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    pub version: u32,
    pub info: Vec<u8>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub save: Save,
    pub from_backup: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub slot: String,
    pub version: u32,
    pub info: Vec<u8>,
    pub written: SystemTime,
    pub bytes: u64,
}

pub struct Saves {
    store: Arc<Store>,
    #[cfg(not(target_family = "wasm"))]
    writing: Option<Receiver<Result<()>>>,
    #[cfg(target_family = "wasm")]
    writing: Option<Result<()>>,
}

struct Head {
    version: u32,
    info: usize,
    body: usize,
    written: u64,
    sums: [u64; 2],
}

fn broken(slot: &str, reason: &str) -> Error {
    Error::new("platform.saves", format!("{slot}: {reason}"))
}

fn sum(bytes: &[u8]) -> u64 {
    let (whole, rest) = bytes.as_chunks::<8>();
    let mut sum = 0xcbf2_9ce4_8422_2325_u64 ^ bytes.len() as u64;
    for word in whole {
        sum = (sum ^ u64::from_le_bytes(*word)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        sum ^= sum >> 29;
    }
    Fnv::default().write(&sum.to_le_bytes()).write(rest).finish()
}

impl Head {
    fn read(bytes: &[u8]) -> Option<Self> {
        let words = bytes.get(..HEAD)?;
        let word = |at: usize| {
            let part = words[at..at + 8].first_chunk::<8>();
            part.map(|part| u64::from_le_bytes(*part))
        };
        if words[..8] != MARK {
            return None;
        }
        let lengths = word(8)?;
        let head = Self {
            version: u32::try_from(word(16)?).ok()?,
            info: usize::try_from(lengths >> 40).ok()?,
            body: usize::try_from(lengths & MOST_BODY).ok()?,
            written: word(24)?,
            sums: [word(32)?, word(40)?],
        };
        (head.info <= MOST_INFO).then_some(head)
    }
}

fn pack(save: &Save) -> Result<Vec<u8>> {
    if save.info.len() > MOST_INFO || save.body.len() as u64 > MOST_BODY {
        return Err(Error::new("platform.saves", "too large"));
    }
    let now = store::since_epoch().as_millis() as u64;
    let lengths = (save.info.len() as u64) << 40 | save.body.len() as u64;
    let mut bytes = Vec::with_capacity(HEAD + save.info.len() + save.body.len());
    bytes.extend(MARK);
    for word in [lengths, u64::from(save.version), now] {
        bytes.extend(word.to_le_bytes());
    }
    let info = sum(&save.info) ^ sum(&bytes);
    bytes.extend(info.to_le_bytes());
    bytes.extend(sum(&save.body).to_le_bytes());
    bytes.extend(&save.info);
    bytes.extend(&save.body);
    Ok(bytes)
}

fn info_of(bytes: &[u8]) -> Option<(Head, &[u8])> {
    let head = Head::read(bytes)?;
    let info = bytes.get(HEAD..HEAD + head.info)?;
    let right = sum(info) ^ sum(&bytes[..32]) == head.sums[0];
    right.then_some((head, info))
}

fn unpack(bytes: &[u8]) -> Option<Save> {
    let (head, info) = info_of(bytes)?;
    let body = bytes.get(HEAD + head.info..)?;
    let right = body.len() == head.body && sum(body) == head.sums[1];
    right.then(|| Save {
        version: head.version,
        info: info.to_vec(),
        body: body.to_vec(),
    })
}

fn check(slot: &str) -> Result<()> {
    let plain =
        |letter: u8| letter.is_ascii_lowercase() || letter.is_ascii_digit() || b"-_".contains(&letter);
    if slot.is_empty() || slot.len() > MOST_NAME || !slot.bytes().all(plain) {
        return Err(broken(slot, "a slot is named with a to z, 0 to 9, - and _"));
    }
    Ok(())
}

impl Saves {
    pub fn open(game: &str) -> Result<Self> {
        Ok(Self::with(Store::of_game(game)?))
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn at(folder: &std::path::Path) -> Result<Self> {
        Ok(Self::with(Store::at(folder)?))
    }

    fn with(store: Store) -> Self {
        Self {
            store: Arc::new(store),
            writing: None,
        }
    }

    pub fn write(&self, slot: &str, save: &Save) -> Result<()> {
        check(slot)?;
        self.store.write(slot, &pack(save)?)
    }

    pub fn read(&self, slot: &str) -> Result<Loaded> {
        check(slot)?;
        let mut found = false;
        for from_backup in [false, true] {
            if let Some(bytes) = self.store.read(slot, from_backup)? {
                found = true;
                if let Some(save) = unpack(&bytes) {
                    return Ok(Loaded { save, from_backup });
                }
            }
        }
        Err(broken(slot, if found { "damaged" } else { "empty slot" }))
    }

    pub fn read_as(&self, slot: &str, version: u32, upgrades: &[Upgrade]) -> Result<Loaded> {
        let mut loaded = self.read(slot)?;
        let save = &mut loaded.save;
        if save.version > version {
            return Err(broken(slot, "written by a newer version of the game"));
        }
        let steps = (version - save.version) as usize;
        let first = upgrades.len().checked_sub(steps);
        let first = first.ok_or_else(|| broken(slot, "too old"))?;
        for upgrade in &upgrades[first..] {
            save.body = upgrade(std::mem::take(&mut save.body))?;
        }
        save.version = version;
        Ok(loaded)
    }

    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for slot in self.store.slots()? {
            let heads = [false, true].map(|backup| self.store.start(&slot, backup, HEAD + MOST_INFO));
            for (start, bytes) in heads.into_iter().flatten() {
                if let Some((head, info)) = info_of(&start) {
                    entries.push(Entry {
                        version: head.version,
                        info: info.to_vec(),
                        written: UNIX_EPOCH + Duration::from_millis(head.written),
                        bytes,
                        slot,
                    });
                    break;
                }
            }
        }
        entries.sort_by(|a, b| b.written.cmp(&a.written).then_with(|| a.slot.cmp(&b.slot)));
        Ok(entries)
    }

    pub fn delete(&self, slot: &str) -> Result<()> {
        check(slot)?;
        self.store.delete(slot)
    }

    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }
}

#[cfg(not(target_family = "wasm"))]
impl Saves {
    pub fn write_later(&mut self, slot: &str, save: Save) -> Result<()> {
        check(slot)?;
        if self.busy() {
            return Err(broken(slot, "another save is being written"));
        }
        let (done, writing) = channel();
        let (store, slot) = (self.store.clone(), slot.to_owned());
        std::thread::Builder::new()
            .name("save".into())
            .spawn(move || {
                let _ = done.send(pack(&save).and_then(|bytes| store.write(&slot, &bytes)));
            })
            .map_err(Error::wrap("platform.saves", "start thread"))?;
        self.writing = Some(writing);
        Ok(())
    }

    pub fn written(&mut self) -> Option<Result<()>> {
        let result = self.writing.as_ref()?.try_recv().ok()?;
        self.writing = None;
        Some(result)
    }
}

#[cfg(target_family = "wasm")]
impl Saves {
    pub fn write_later(&mut self, slot: &str, save: Save) -> Result<()> {
        self.writing = Some(self.write(slot, &save));
        Ok(())
    }

    pub fn written(&mut self) -> Option<Result<()>> {
        self.writing.take()
    }
}

#[cfg(not(target_family = "wasm"))]
impl Drop for Saves {
    fn drop(&mut self) {
        if let Some(writing) = self.writing.take() {
            let _ = writing.recv();
        }
    }
}

#[cfg(test)]
#[path = "saves/tests.rs"]
mod tests;
