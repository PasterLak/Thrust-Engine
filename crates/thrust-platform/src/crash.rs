#[cfg(any(
    windows,
    all(
        target_os = "linux",
        target_env = "gnu",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
mod fault;
mod report;

use crate::saves::home;
use report::{Trail, tell};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use thrust_core::{Error, Result};

const MOST_IN_A_RUN: u32 = 4;
const MOST_FACTS: usize = 32;
const END: &str = "txt";

#[derive(Clone, Copy, Debug)]
pub struct CrashDesc<'a> {
    pub game: &'a str,
    pub version: &'a str,
    pub keep: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashReport {
    pub file: PathBuf,
    pub text: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Crashes(&'static Watch);

#[derive(Debug)]
struct Watch {
    folder: PathBuf,
    title: String,
    keep: usize,
    written: AtomicU32,
    facts: Mutex<Vec<(String, String)>>,
    trail: Mutex<Trail>,
}

static WATCH: OnceLock<Watch> = OnceLock::new();

fn wrong(error: impl std::fmt::Display) -> Error {
    Error::new("platform.crashes", error)
}

fn reports(folder: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|path| path.extension().is_some_and(|end| end == END))
        .collect();
    files.sort_unstable();
    files
}

impl Crashes {
    pub fn watch(desc: CrashDesc<'_>) -> Result<Self> {
        if desc.game.is_empty() || desc.game.contains(['/', '\\', ':']) || desc.game.starts_with('.') {
            return Err(wrong("the name of the game must be the name of a folder"));
        }
        let home = home().ok_or_else(|| wrong("no folder for the reports"))?;
        Self::watch_at(home.join(desc.game).join("crashes"), desc)
    }

    pub fn watch_at(folder: impl Into<PathBuf>, desc: CrashDesc<'_>) -> Result<Self> {
        let folder = folder.into();
        fs::create_dir_all(&folder).map_err(wrong)?;
        let watch = Watch {
            folder,
            title: format!("{} {}", desc.game, desc.version),
            keep: desc.keep.max(1),
            written: AtomicU32::new(0),
            facts: Mutex::default(),
            trail: Mutex::default(),
        };
        if WATCH.set(watch).is_err() {
            return Err(wrong("crashes are already watched"));
        }
        let own = Self(WATCH.get().ok_or_else(|| wrong("nothing is watched"))?);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let stack = std::backtrace::Backtrace::force_capture().to_string();
            own.0.write(&panic.to_string(), &report::from_panic(&stack));
            before(panic);
        }));
        #[cfg(any(
            windows,
            all(
                target_os = "linux",
                target_env = "gnu",
                any(target_arch = "x86_64", target_arch = "aarch64")
            )
        ))]
        fault::watch(own.0)?;
        Ok(own)
    }

    pub fn fact(&self, name: &str, value: &str) {
        let mut facts = self.0.facts.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = facts.iter_mut().find(|(known, _)| known == name) {
            value.clone_into(known);
        } else if facts.len() < MOST_FACTS {
            facts.push((name.to_owned(), value.to_owned()));
        }
    }

    pub fn failed(&self, error: &Error) {
        self.0.write(&error.to_string(), "");
    }

    pub fn reports(&self) -> Vec<CrashReport> {
        let read = |file: PathBuf| {
            let text = String::from_utf8_lossy(&fs::read(&file).ok()?).into_owned();
            Some(CrashReport { file, text })
        };
        reports(&self.0.folder)
            .into_iter()
            .rev()
            .filter_map(read)
            .collect()
    }

    pub fn forget(&self, report: &CrashReport) -> Result<()> {
        if report.file.parent() != Some(&self.0.folder) {
            return Err(wrong("this is no report of this game"));
        }
        fs::remove_file(&report.file).map_err(wrong)
    }
}

pub fn trail(text: &str) {
    if let Some(watch) = WATCH.get() {
        let mut trail = watch.trail.lock().unwrap_or_else(PoisonError::into_inner);
        trail.add(text);
    }
}

impl Watch {
    fn write(&self, cause: &str, stack: &str) {
        let count = self.written.fetch_add(1, Ordering::Relaxed);
        if count >= MOST_IN_A_RUN {
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| now.as_secs());
        let text = tell(self, now, cause, stack);
        let name = format!("{now:012}-{}-{count}.{END}", std::process::id());
        let known = reports(&self.folder);
        let spare = (known.len() + 1).saturating_sub(self.keep);
        for old in &known[..spare.min(known.len())] {
            let _ = fs::remove_file(old);
        }
        let _ = fs::write(self.folder.join(name), text);
    }
}
