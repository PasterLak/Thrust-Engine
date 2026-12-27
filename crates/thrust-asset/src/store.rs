use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use thrust_core::{Error, Fnv, Result};

const VERSION: &[u8] = b"cook-4";
const MAGIC: &[u8; 8] = b"THRPAK01";
const ENTRY_BYTES: usize = 32;
#[cfg(not(target_family = "wasm"))]
const LEVEL: i32 = 19;

enum Saved {
    File(PathBuf),
    Bytes(Vec<u8>),
    Open(PathBuf),
}

enum Source {
    Folder {
        root: PathBuf,
        cache: PathBuf,
        used: Mutex<HashMap<u64, Saved>>,
    },
    Pack {
        path: PathBuf,
        entries: Table,
    },
    Memory {
        bytes: Vec<u8>,
        entries: Table,
    },
}

type Table = HashMap<u64, (Range<u64>, usize)>;

pub struct AssetStore(Source);

impl AssetStore {
    pub fn folder(root: &Path, cache: &Path) -> Self {
        Self(Source::Folder {
            root: root.to_owned(),
            cache: cache.to_owned(),
            used: Mutex::default(),
        })
    }

    pub fn pack(path: &Path) -> Result<Self> {
        let size = fs::metadata(path)
            .map_err(Error::wrap("asset.pack", path.display()))?
            .len();
        Self::pack_within(path, 0..size)
    }

    pub fn pack_within(path: &Path, part: Range<u64>) -> Result<Self> {
        let wrap = || Error::wrap("asset.pack", path.display());
        let mut file = File::open(path).map_err(wrap())?;
        file.seek(SeekFrom::Start(part.start)).map_err(wrap())?;
        let size = part.end.saturating_sub(part.start);
        let mut entries = read_table(MAGIC, &mut file, size).ok_or_else(|| {
            Error::new(
                "asset.pack",
                format!("{} is damaged or has another version", path.display()),
            )
        })?;
        for (range, _) in entries.values_mut() {
            *range = range.start + part.start..range.end + part.start;
        }
        Ok(Self(Source::Pack {
            path: path.to_owned(),
            entries,
        }))
    }

    pub(crate) fn held(bytes: Vec<u8>, entries: Table) -> Self {
        Self(Source::Memory { bytes, entries })
    }

    pub fn side_file(&self, name: &str) -> PathBuf {
        match &self.0 {
            Source::Folder { cache, .. } => cache.join(name),
            Source::Pack { path, .. } => path.with_file_name(name),
            Source::Memory { .. } => PathBuf::from(name),
        }
    }

    pub fn is_pack(&self) -> bool {
        !matches!(self.0, Source::Folder { .. })
    }

    pub fn cooked(
        &self,
        source: &str,
        settings: &str,
        cook: impl FnOnce(&Path) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        self.cooked_part(source, settings, 0, |_| Some(0), cook)
    }

    pub fn cooked_part(
        &self,
        source: &str,
        settings: &str,
        header: usize,
        skip: impl Fn(&[u8]) -> Option<usize>,
        cook: impl FnOnce(&Path) -> Result<Vec<u8>>,
    ) -> Result<Vec<u8>> {
        let damaged = || Error::new("asset.cache", format!("{source} is damaged"));
        let trim = |mut bytes: Vec<u8>| {
            let skipped = bytes.get(..header).and_then(&skip).ok_or_else(damaged)?;
            if skipped > bytes.len() - header {
                return Err(damaged());
            }
            bytes.drain(header..header + skipped);
            Ok(bytes)
        };
        let key = key(source, settings);
        let Source::Folder { root, cache, used } = &self.0 else {
            return trim(self.packed(key, source)?);
        };
        let file = root.join(source);
        let target = cache.join(format!("{:016x}.bin", stamp(key, &file)?));
        let bytes = match read_part(&target, header, &skip) {
            Ok(bytes) => bytes,
            Err(_) => {
                let bytes = cook(&file)?;
                write_atomically(&target, &bytes)?;
                trim(bytes)?
            }
        };
        used.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Saved::File(target));
        Ok(bytes)
    }

    pub fn embedded(&self, name: &str) -> Result<Vec<u8>> {
        self.packed(key(name, ""), name)
    }

    pub fn embed(&self, name: &str, bytes: Vec<u8>) {
        if let Source::Folder { used, .. } = &self.0 {
            let mut used = used.lock().unwrap_or_else(PoisonError::into_inner);
            used.insert(key(name, ""), Saved::Bytes(bytes));
        }
    }

    pub fn export(&self, path: &Path) -> Result<()> {
        let Source::Folder { used, .. } = &self.0 else {
            return Err(Error::new("asset.pack", "a pack cannot be exported again"));
        };
        let used = used.lock().unwrap_or_else(PoisonError::into_inner);
        let mut keys: Vec<_> = used.keys().copied().collect();
        keys.sort_unstable();
        let blobs = compress_all(&keys, &used)?;
        let sizes: Vec<_> = keys
            .iter()
            .zip(&blobs)
            .map(|(key, (size, blob))| (*key, blob.len(), *size))
            .collect();
        let mut output = table(MAGIC, &sizes);
        output.extend(blobs.iter().flat_map(|(_, blob)| blob));
        write_atomically(path, &output)
    }

    pub fn packed_start<const LENGTH: usize>(&self, source: &str, settings: &str) -> Result<[u8; LENGTH]> {
        let wrap = || Error::wrap("asset.pack", source);
        let key = key(source, settings);
        if let Some(bytes) = self.in_memory(key, source)? {
            let damaged = || Error::new("asset.pack", format!("{source} is damaged"));
            return bytes.first_chunk().copied().ok_or_else(damaged);
        }
        let (file, range, _) = self.find(key, source)?;
        let mut start = [0; LENGTH];
        unpack_start(file.take(range.end - range.start), &mut start).map_err(wrap())?;
        Ok(start)
    }

    fn in_memory(&self, key: u64, name: &str) -> Result<Option<&[u8]>> {
        let Source::Memory { bytes, entries } = &self.0 else {
            return Ok(None);
        };
        let missing = || Error::new("asset.missing", format!("{name} is not in the pack"));
        let (range, _) = entries.get(&key).ok_or_else(missing)?;
        Ok(Some(&bytes[range.start as usize..range.end as usize]))
    }

    fn find(&self, key: u64, name: &str) -> Result<(File, &Range<u64>, &usize)> {
        let missing = || Error::new("asset.missing", format!("{name} is not in the pack"));
        let Source::Pack { path, entries } = &self.0 else {
            return Err(missing());
        };
        let (range, size) = entries.get(&key).ok_or_else(missing)?;
        let wrap = || Error::wrap("asset.pack", name);
        let mut file = File::open(path).map_err(wrap())?;
        file.seek(SeekFrom::Start(range.start)).map_err(wrap())?;
        Ok((file, range, size))
    }

    fn packed(&self, key: u64, name: &str) -> Result<Vec<u8>> {
        if let Some(bytes) = self.in_memory(key, name)? {
            return Ok(bytes.to_vec());
        }
        let (mut file, range, size) = self.find(key, name)?;
        let wrap = || Error::wrap("asset.pack", name);
        let mut packed = vec![0; (range.end - range.start) as usize];
        file.read_exact(&mut packed).map_err(wrap())?;
        let bytes = unpack(&packed, *size).map_err(wrap())?;
        if bytes.len() == *size {
            Ok(bytes)
        } else {
            Err(Error::new("asset.pack", format!("{name} is damaged")))
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn pack(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut compressor = zstd::bulk::Compressor::new(LEVEL)?;
    compressor.include_checksum(true)?;
    compressor.compress(bytes)
}

#[cfg(not(target_family = "wasm"))]
fn unpack(bytes: &[u8], size: usize) -> std::io::Result<Vec<u8>> {
    let mut unpacked = Vec::new();
    unpacked
        .try_reserve_exact(size)
        .map_err(|_| std::io::ErrorKind::OutOfMemory)?;
    zstd::bulk::Decompressor::new()?.decompress_to_buffer(bytes, &mut unpacked)?;
    Ok(unpacked)
}

#[cfg(not(target_family = "wasm"))]
fn unpack_start(packed: impl Read, start: &mut [u8]) -> std::io::Result<()> {
    zstd::stream::read::Decoder::new(packed)?.read_exact(start)
}

#[cfg(target_family = "wasm")]
fn unpack_start(_: impl Read, _: &mut [u8]) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_family = "wasm")]
fn pack(_: &[u8]) -> std::io::Result<Vec<u8>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(target_family = "wasm")]
fn unpack(_: &[u8], _: usize) -> std::io::Result<Vec<u8>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub(crate) fn table(magic: &[u8; 8], sizes: &[(u64, usize, usize)]) -> Vec<u8> {
    let mut output = magic.to_vec();
    output.extend_from_slice(&(sizes.len() as u64).to_le_bytes());
    let mut start = 0;
    for (key, packed, size) in sizes {
        for value in [*key, start, *packed as u64, *size as u64] {
            output.extend_from_slice(&value.to_le_bytes());
        }
        start += *packed as u64;
    }
    output
}

fn compress_all(keys: &[u64], used: &HashMap<u64, Saved>) -> Result<Vec<(usize, Vec<u8>)>> {
    thrust_core::parallel::map(keys, |key| {
        let bytes = match &used[key] {
            Saved::File(path) | Saved::Open(path) => {
                fs::read(path).map_err(Error::wrap("asset.cache", path.display()))?
            }
            Saved::Bytes(bytes) => bytes.clone(),
        };
        if matches!(used[key], Saved::Open(_)) {
            return Ok((bytes.len(), bytes));
        }
        let blob = pack(&bytes).map_err(Error::wrap("asset.pack", "compress"))?;
        Ok((bytes.len(), blob))
    })
}

fn read_part(path: &Path, header: usize, skip: impl Fn(&[u8]) -> Option<usize>) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len() as usize;
    let mut bytes = vec![0; header];
    file.read_exact(&mut bytes)?;
    let skipped = skip(&bytes).ok_or(std::io::ErrorKind::InvalidData)?;
    bytes.reserve_exact(size.saturating_sub(header + skipped));
    file.seek(SeekFrom::Current(skipped as i64))?;
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn read_table(magic: &[u8; 8], source: &mut impl Read, size: u64) -> Option<Table> {
    let mut start = [0; 16];
    source.read_exact(&mut start).ok()?;
    let word = |data: &[u8], offset: usize| Some(u64::from_le_bytes(*data.get(offset..)?.first_chunk()?));
    if start[..8] != *magic {
        return None;
    }
    let length = word(&start, 8)?.checked_mul(ENTRY_BYTES as u64)?;
    let body = length.checked_add(16)?;
    let limit = size.checked_sub(body)?;
    let mut table = vec![0; usize::try_from(length).ok()?];
    source.read_exact(&mut table).ok()?;
    let mut entries = HashMap::with_capacity(table.len() / ENTRY_BYTES);
    for entry in table.as_chunks::<ENTRY_BYTES>().0 {
        let first = word(entry, 8)?;
        let end = first.checked_add(word(entry, 16)?).filter(|end| *end <= limit)?;
        let unpacked = usize::try_from(word(entry, 24)?).ok()?;
        entries.insert(word(entry, 0)?, (body + first..body + end, unpacked));
    }
    Some(entries)
}

pub(crate) fn key(source: &str, settings: &str) -> u64 {
    Fnv::default()
        .write(VERSION)
        .write(source.as_bytes())
        .write(&[0])
        .write(settings.as_bytes())
        .finish()
}

fn stamp(key: u64, file: &Path) -> Result<u64> {
    let metadata = fs::metadata(file).map_err(Error::wrap("asset.missing", file.display()))?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
    let modified = modified.map_or(0, |time| time.as_nanos());
    let hash = Fnv::default()
        .write(&key.to_le_bytes())
        .write(&metadata.len().to_le_bytes());
    Ok(hash.write(&modified.to_le_bytes()).finish())
}

fn write_atomically(target: &Path, bytes: &[u8]) -> Result<()> {
    static WRITES: AtomicU32 = AtomicU32::new(0);
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder).map_err(Error::wrap("asset.write", folder.display()))?;
    }
    let number = WRITES.fetch_add(1, Ordering::Relaxed);
    let partial = target.with_extension(format!("{}-{number}.partial", std::process::id()));
    let written = fs::write(&partial, bytes)
        .map_err(Error::wrap("asset.write", partial.display()))
        .and_then(|()| fs::rename(&partial, target).map_err(Error::wrap("asset.write", target.display())));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

pub(crate) struct Cooked {
    path: PathBuf,
    range: Range<u64>,
}

impl Cooked {
    pub fn size(&self) -> u64 {
        self.range.end - self.range.start
    }

    pub fn read(&self, part: Range<u64>) -> Result<Vec<u8>> {
        let wrap = || Error::wrap("asset.pages", self.path.display());
        if part.end > self.size() || part.start > part.end {
            return Err(Error::new(
                "asset.pages",
                format!("{} ends too early", self.path.display()),
            ));
        }
        let mut file = File::open(&self.path).map_err(wrap())?;
        file.seek(SeekFrom::Start(self.range.start + part.start))
            .map_err(wrap())?;
        let mut bytes = vec![0; (part.end - part.start) as usize];
        file.read_exact(&mut bytes).map_err(wrap())?;
        Ok(bytes)
    }
}

impl AssetStore {
    pub(crate) fn cooked_file(
        &self,
        source: &str,
        settings: &str,
        cook: impl FnOnce(&Path) -> Result<Vec<u8>>,
    ) -> Result<Cooked> {
        let key = key(source, settings);
        let Source::Folder { root, cache, used } = &self.0 else {
            let (_, range, size) = self.find(key, source)?;
            let Source::Pack { path, .. } = &self.0 else {
                return Err(Error::new("asset.pages", "pages need a pack on disk"));
            };
            if range.end - range.start != *size as u64 {
                return Err(Error::new(
                    "asset.pages",
                    format!("{source} is packed for reading at once"),
                ));
            }
            return Ok(Cooked {
                path: path.clone(),
                range: range.clone(),
            });
        };
        let file = root.join(source);
        let target = cache.join(format!("{:016x}.bin", stamp(key, &file)?));
        if fs::metadata(&target).is_err() {
            write_atomically(&target, &cook(&file)?)?;
        }
        let size = fs::metadata(&target)
            .map_err(Error::wrap("asset.cache", target.display()))?
            .len();
        used.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, Saved::Open(target.clone()));
        Ok(Cooked {
            path: target,
            range: 0..size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_with_a_wrong_size_is_refused() {
        let packed = pack(&[7; 5000]).unwrap();
        assert_eq!(unpack(&packed, 5000).unwrap(), [7; 5000]);
        for size in [4999, isize::MAX as usize, usize::MAX] {
            assert!(unpack(&packed, size).is_err());
        }
    }

    #[test]
    fn many_threads_cook_the_same_source() {
        let root = std::env::temp_dir().join(format!("thrust-cook-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.txt"), "source").unwrap();
        let store = AssetStore::folder(&root, &root.join("cache"));
        for round in 0..20 {
            let settings = round.to_string();
            let barrier = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for _ in 0..8 {
                    scope.spawn(|| {
                        barrier.wait();
                        let cooked = store.cooked("a.txt", &settings, |_| Ok(vec![7; 200_000]));
                        assert_eq!(cooked.unwrap(), [7; 200_000]);
                    });
                }
            });
        }
        let left = fs::read_dir(root.join("cache")).unwrap().count();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(left, 20);
    }

    #[test]
    fn exported_pack_returns_cooked_data_without_sources() {
        let root = std::env::temp_dir().join(format!("thrust-pack-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.txt"), "source").unwrap();
        let store = AssetStore::folder(&root, &root.join("cache"));
        let cooked = store.cooked("a.txt", "x", |_| Ok(vec![7; 5000])).unwrap();
        store.embed("shader", vec![1, 2, 3]);
        let file = root.join("out.pak");
        store.export(&file).unwrap();
        let pack = AssetStore::pack(&file).unwrap();
        assert_eq!(pack.cooked("a.txt", "x", |_| Ok(Vec::new())).unwrap(), cooked);
        assert_eq!(pack.embedded("shader").unwrap(), [1, 2, 3]);
        assert_eq!(pack.packed_start::<4>("a.txt", "x").unwrap(), [7; 4]);
        assert!(pack.packed_start::<4>("a.txt", "y").is_err());
        for source in [&store, &pack] {
            let part = source.cooked_part(
                "a.txt",
                "x",
                10,
                |header| Some(header.len() * 100),
                |_| Ok(Vec::new()),
            );
            assert_eq!(part.unwrap().len(), 4000);
        }
        assert!(pack.cooked("a.txt", "y", |_| Ok(Vec::new())).is_err());
        fs::remove_file(root.join("a.txt")).unwrap();
        assert_eq!(pack.cooked("a.txt", "x", |_| Ok(Vec::new())).unwrap(), cooked);
        let bytes = fs::read(&file).unwrap();
        let package = root.join("package.zip");
        fs::write(&package, [&[9; 77], &bytes[..], &[9; 5]].concat()).unwrap();
        let inner = AssetStore::pack_within(&package, 77..77 + bytes.len() as u64).unwrap();
        assert_eq!(inner.cooked("a.txt", "x", |_| Ok(Vec::new())).unwrap(), cooked);
        for length in [0, 7, 15, 40, bytes.len() - 1] {
            assert!(read_table(MAGIC, &mut &bytes[..length], length as u64).is_none());
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
