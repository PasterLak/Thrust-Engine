use crate::store::{MAGIC, Table, read_table, table};
use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use thrust_core::{Error, Result};

const UPDATE: &[u8; 8] = b"THRUPD01";
const SIGNED_FOR: &[u8] = b"thrust pack update 1";
const HASH: usize = 64;
const SIGNATURE: usize = 64;
const ROW: usize = 32;
const FIXED: usize = HASH * 2 + 8;
const MOST_ROWS: u64 = 1 << 22;
const KEPT: u64 = u64::MAX;

pub struct UpdateKey(SigningKey);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdateProof(pub [u8; 32]);

struct Row {
    key: u64,
    packed: u64,
    size: u64,
    place: u64,
}

impl UpdateKey {
    pub fn new(secret: [u8; 32]) -> Self {
        Self(SigningKey::from_bytes(&secret))
    }

    pub fn random() -> Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(Error::wrap("asset.update", "no random numbers"))?;
        Ok(Self::new(secret))
    }

    pub fn secret(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn proof(&self) -> UpdateProof {
        UpdateProof(self.0.verifying_key().to_bytes())
    }
}

fn damaged() -> Error {
    Error::new("asset.update", "the update is damaged")
}

fn wrong(path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    Error::wrap("asset.update", path.display())
}

fn open(path: &Path) -> Result<(BufReader<File>, u64)> {
    let file = File::open(path).map_err(wrong(path))?;
    let size = file.metadata().map_err(wrong(path))?.len();
    Ok((BufReader::new(file), size))
}

fn rows_of(path: &Path) -> Result<(BufReader<File>, Table)> {
    let (mut file, size) = open(path)?;
    let entries = read_table(MAGIC, &mut file, size).ok_or_else(|| {
        Error::new(
            "asset.update",
            format_args!("{} is not a pack of this version", path.display()),
        )
    })?;
    Ok((file, entries))
}

fn hash_of(path: &Path) -> Result<[u8; HASH]> {
    let (mut file, size) = open(path)?;
    let mut hasher = Blake2b512::new();
    copy(&mut file, size, |bytes| {
        hasher.update(bytes);
        Ok(())
    })
    .map_err(wrong(path))?;
    Ok(hasher.finalize().into())
}

fn copy(
    source: &mut impl Read,
    mut left: u64,
    mut take: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut buffer = vec![0; 1 << 16];
    while left > 0 {
        let part = left.min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..part])?;
        take(&buffer[..part])?;
        left -= part as u64;
    }
    Ok(())
}

fn blob(file: &mut BufReader<File>, start: u64, length: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    copy(file, length, |part| {
        bytes.extend_from_slice(part);
        Ok(())
    })?;
    Ok(bytes)
}

fn signed(head: &[u8]) -> Vec<u8> {
    [SIGNED_FOR, head].concat()
}

fn written(target: &Path, write: impl FnOnce(&mut BufWriter<File>) -> Result<()>) -> Result<()> {
    let partial = target.with_extension(format!("{}.partial", std::process::id()));
    let file = File::create(&partial).map_err(wrong(&partial))?;
    let mut output = BufWriter::new(file);
    let done = write(&mut output).and_then(|()| {
        let file = output
            .into_inner()
            .map_err(|error| wrong(&partial)(error.into_error()))?;
        file.sync_all().map_err(wrong(&partial))?;
        drop(file);
        fs::rename(&partial, target).map_err(wrong(target))
    });
    if done.is_err() {
        let _ = fs::remove_file(&partial);
    }
    done
}

pub fn make_update(old: &Path, new: &Path, update: &Path, key: &UpdateKey) -> Result<()> {
    let (mut old_file, old_rows) = rows_of(old)?;
    let (mut new_file, new_rows) = rows_of(new)?;
    let mut entries: Vec<_> = new_rows.iter().collect();
    entries.sort_unstable_by_key(|(_, (range, _))| range.start);
    let (mut head, mut fresh) = (Vec::new(), Vec::new());
    head.extend_from_slice(&hash_of(old)?);
    head.extend_from_slice(&hash_of(new)?);
    head.extend_from_slice(&(entries.len() as u64).to_le_bytes());
    let mut place = 0;
    for (key, (range, size)) in entries {
        let length = range.end - range.start;
        let before = old_rows.get(key);
        let before = before.filter(|(other, old_size)| other.end - other.start == length && old_size == size);
        let same = match before {
            Some((other, _)) => {
                blob(&mut old_file, other.start, length).map_err(wrong(old))?
                    == blob(&mut new_file, range.start, length).map_err(wrong(new))?
            }
            None => false,
        };
        let at = if same { KEPT } else { place };
        for value in [*key, length, *size as u64, at] {
            head.extend_from_slice(&value.to_le_bytes());
        }
        if !same {
            fresh.push(range.clone());
            place += length;
        }
    }
    let signature = key.0.sign(&signed(&head)).to_bytes();
    written(update, |output| {
        for part in [UPDATE.as_slice(), &signature, &head] {
            output.write_all(part).map_err(wrong(update))?;
        }
        for range in fresh {
            new_file.seek(SeekFrom::Start(range.start)).map_err(wrong(new))?;
            copy(&mut new_file, range.end - range.start, |part| {
                output.write_all(part)
            })
            .map_err(wrong(update))?;
        }
        Ok(())
    })
}

fn checked_head(file: &mut BufReader<File>, size: u64, proof: &UpdateProof) -> Result<Vec<u8>> {
    let mut start = [0; 8 + SIGNATURE];
    file.read_exact(&mut start).map_err(|_| damaged())?;
    let mut head = vec![0; FIXED];
    file.read_exact(&mut head).map_err(|_| damaged())?;
    let count = word(&head, HASH * 2)?;
    let rest = size.saturating_sub((start.len() + FIXED) as u64);
    if start[..8] != *UPDATE || count > MOST_ROWS || count * ROW as u64 > rest {
        return Err(damaged());
    }
    head.resize(FIXED + count as usize * ROW, 0);
    file.read_exact(&mut head[FIXED..]).map_err(|_| damaged())?;
    let signature = Signature::from_slice(&start[8..]).map_err(|_| damaged())?;
    VerifyingKey::from_bytes(&proof.0)
        .and_then(|key| key.verify_strict(&signed(&head), &signature))
        .map_err(|_| {
            Error::new(
                "asset.update_signature",
                "the update is not signed by the maker of the game",
            )
        })?;
    Ok(head)
}

fn word(bytes: &[u8], start: usize) -> Result<u64> {
    let word = bytes.get(start..).and_then(|bytes| bytes.first_chunk());
    word.map(|word| u64::from_le_bytes(*word)).ok_or_else(damaged)
}

pub fn apply_update(old: &Path, update: &Path, target: &Path, proof: &UpdateProof) -> Result<()> {
    let (mut fresh, size) = open(update)?;
    let head = checked_head(&mut fresh, size, proof)?;
    if hash_of(old)? != head[..HASH] {
        return Err(Error::new(
            "asset.update_base",
            format_args!("the update is not made for {}", old.display()),
        ));
    }
    let (mut kept, old_rows) = rows_of(old)?;
    let old_rows: HashMap<_, _> = old_rows
        .into_iter()
        .map(|(key, (range, _))| (key, range))
        .collect();
    let rows = head[FIXED..].as_chunks::<ROW>().0.iter().map(|row| {
        Ok(Row {
            key: word(row, 0)?,
            packed: word(row, 8)?,
            size: word(row, 16)?,
            place: word(row, 24)?,
        })
    });
    let rows = rows.collect::<Result<Vec<_>>>()?;
    let sizes: Vec<_> = rows
        .iter()
        .map(|row| (row.key, row.packed as usize, row.size as usize))
        .collect();
    let body = (8 + SIGNATURE + head.len()) as u64;
    written(target, |output| {
        let mut hasher = Blake2b512::new();
        let mut put = |part: &[u8]| {
            hasher.update(part);
            output.write_all(part)
        };
        put(&table(MAGIC, &sizes)).map_err(wrong(target))?;
        for row in &rows {
            let (source, start) = if row.place == KEPT {
                let range = old_rows.get(&row.key).ok_or_else(damaged)?;
                (&mut kept, range.start)
            } else {
                (&mut fresh, body.checked_add(row.place).ok_or_else(damaged)?)
            };
            source.seek(SeekFrom::Start(start)).map_err(wrong(update))?;
            copy(source, row.packed, &mut put).map_err(wrong(update))?;
        }
        if hasher.finalize()[..] != head[HASH..HASH * 2] {
            return Err(damaged());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests;
