use std::time::Duration;
use thrust_core::{Error, Result};

const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) struct Store {
    game: String,
}

pub(super) fn since_epoch() -> Duration {
    Duration::from_millis(js_sys::Date::now() as u64)
}

fn storage() -> Result<web_sys::Storage> {
    let window = web_sys::window().and_then(|window| window.local_storage().ok().flatten());
    window.ok_or_else(|| Error::new("platform.saves", "the browser keeps no data for this page"))
}

fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4 + 1);
    text.push(char::from(b'0' + (bytes.len() % 3) as u8));
    for part in bytes.chunks(3) {
        let word = part.iter().fold(0, |word, byte| word << 8 | u32::from(*byte));
        let word = word << (8 * (3 - part.len()));
        for shift in [18, 12, 6, 0] {
            text.push(char::from(LETTERS[(word >> shift) as usize & 63]));
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let (rest, letters) = text.as_bytes().split_first()?;
    let mut bytes = Vec::with_capacity(letters.len() / 4 * 3);
    for part in letters.as_chunks::<4>().0 {
        let mut word = 0;
        for letter in part {
            let place = LETTERS.iter().position(|own| own == letter)?;
            word = word << 6 | place as u32;
        }
        bytes.extend(&word.to_be_bytes()[1..]);
    }
    let extra = [0, 2, 1][usize::from(rest.checked_sub(b'0')?).min(2)];
    bytes.truncate(bytes.len() - extra.min(bytes.len()));
    Some(bytes)
}

impl Store {
    pub fn of_game(game: &str) -> Result<Self> {
        storage()?;
        Ok(Self { game: game.into() })
    }

    fn name(&self, slot: &str, backup: bool) -> String {
        let end = if backup { "backup" } else { "save" };
        format!("{}/{slot}.{end}", self.game)
    }

    pub fn write(&self, slot: &str, bytes: &[u8]) -> Result<()> {
        let storage = storage()?;
        let full = |_| Error::new("platform.saves", "the browser has no room left");
        let name = self.name(slot, false);
        if let Ok(Some(old)) = storage.get_item(&name) {
            let _ = storage.set_item(&self.name(slot, true), &old);
        }
        storage.set_item(&name, &encode(bytes)).map_err(full)
    }

    pub fn read(&self, slot: &str, backup: bool) -> Result<Option<Vec<u8>>> {
        let text = storage()?.get_item(&self.name(slot, backup)).ok().flatten();
        Ok(text.map(|text| decode(&text).unwrap_or_default()))
    }

    pub fn start(&self, slot: &str, backup: bool, _most: usize) -> Option<(Vec<u8>, u64)> {
        let bytes = self.read(slot, backup).ok()??;
        let count = bytes.len() as u64;
        Some((bytes, count))
    }

    pub fn slots(&self) -> Result<Vec<String>> {
        let storage = storage()?;
        let front = format!("{}/", self.game);
        let mut slots = Vec::new();
        for index in 0..storage.length().unwrap_or(0) {
            let name = storage.key(index).ok().flatten().unwrap_or_default();
            let slot = name.strip_prefix(&front).and_then(|name| name.rsplit_once('.'));
            slots.extend(slot.map(|(slot, _)| slot.to_owned()));
        }
        slots.sort();
        slots.dedup();
        Ok(slots)
    }

    pub fn delete(&self, slot: &str) -> Result<()> {
        let storage = storage()?;
        for backup in [false, true] {
            let _ = storage.remove_item(&self.name(slot, backup));
        }
        Ok(())
    }
}
