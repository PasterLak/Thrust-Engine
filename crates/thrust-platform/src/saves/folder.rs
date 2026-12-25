use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thrust_core::{Error, Result};

const END: &str = "save";
const BACKUP: &str = "backup";
const DRAFT: &str = "draft";

pub(super) struct Store {
    folder: PathBuf,
}

pub(super) fn since_epoch() -> Duration {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or(Duration::ZERO)
}

fn wrong<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> Error + 'a {
    move |error| Error::new("platform.saves", format!("{what} {}: {error}", path.display()))
}

fn there<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "android")]
pub(crate) fn home() -> Option<PathBuf> {
    crate::data_folder()
}

#[cfg(not(target_os = "android"))]
pub(crate) fn home() -> Option<PathBuf> {
    let place = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(windows) {
        place("APPDATA")
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        place("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        place("XDG_DATA_HOME").or_else(|| place("HOME").map(|home| home.join(".local/share")))
    }
}

impl Store {
    pub fn of_game(game: &str) -> Result<Self> {
        let bad = |letter: char| letter.is_control() || "/\\:*?\"<>|".contains(letter);
        let trimmed = game.trim_matches(['.', ' ']);
        if trimmed.is_empty() || trimmed != game || game.contains(bad) {
            let reason = format!("{game:?} cannot name a folder");
            return Err(Error::new("platform.saves", reason));
        }
        let home = home().ok_or_else(|| Error::new("platform.saves", "no folder for data"))?;
        Self::at(&home.join(game).join("saves"))
    }

    pub fn at(folder: &Path) -> Result<Self> {
        std::fs::create_dir_all(folder).map_err(wrong("create", folder))?;
        Ok(Self {
            folder: folder.to_owned(),
        })
    }

    fn path(&self, slot: &str, end: &str) -> PathBuf {
        self.folder.join(format!("{slot}.{end}"))
    }

    pub fn write(&self, slot: &str, bytes: &[u8]) -> Result<()> {
        let [draft, path, backup] = [DRAFT, END, BACKUP].map(|end| self.path(slot, end));
        let mut file = File::create(&draft).map_err(wrong("create", &draft))?;
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        written.map_err(wrong("write", &draft))?;
        drop(file);
        let good = there(std::fs::read(&path)).map_err(wrong("read", &path))?;
        if good.is_some_and(|bytes| super::unpack(&bytes).is_some()) {
            std::fs::rename(&path, &backup).map_err(wrong("keep", &path))?;
        }
        std::fs::rename(&draft, &path).map_err(wrong("finish", &path))?;
        #[cfg(unix)]
        if let Ok(folder) = File::open(&self.folder) {
            let _ = folder.sync_all();
        }
        Ok(())
    }

    fn named(&self, slot: &str, backup: bool) -> PathBuf {
        self.path(slot, if backup { BACKUP } else { END })
    }

    pub fn read(&self, slot: &str, backup: bool) -> Result<Option<Vec<u8>>> {
        let path = self.named(slot, backup);
        there(std::fs::read(&path)).map_err(wrong("read", &path))
    }

    pub fn start(&self, slot: &str, backup: bool, most: usize) -> Option<(Vec<u8>, u64)> {
        let file = File::open(self.named(slot, backup)).ok()?;
        let bytes = file.metadata().ok()?.len();
        let mut start = vec![0; super::HEAD];
        let mut file = file.take(most as u64);
        file.read_exact(&mut start).ok()?;
        let info = super::Head::read(&start)?.info;
        start.resize(super::HEAD + info, 0);
        file.read_exact(&mut start[super::HEAD..]).ok()?;
        Some((start, bytes))
    }

    pub fn slots(&self) -> Result<Vec<String>> {
        let mut slots = Vec::new();
        let folder = std::fs::read_dir(&self.folder).map_err(wrong("list", &self.folder))?;
        for file in folder.flatten() {
            let path = file.path();
            let ends = [END, BACKUP]
                .iter()
                .any(|end| path.extension() == Some(end.as_ref()));
            if ends && let Some(slot) = path.file_stem().and_then(|name| name.to_str()) {
                slots.push(slot.to_owned());
            }
        }
        slots.sort();
        slots.dedup();
        Ok(slots)
    }

    pub fn delete(&self, slot: &str) -> Result<()> {
        for end in [END, BACKUP, DRAFT] {
            let path = self.path(slot, end);
            there(std::fs::remove_file(&path)).map_err(wrong("delete", &path))?;
        }
        Ok(())
    }
}
