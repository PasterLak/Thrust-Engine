use crate::project::{Exports, fingerprint};
use libloading::Library;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, mem, process};
use thrust_core::{Error, Result};

const FOLDER: &str = "thrust-reload-";

static COPIES: AtomicU32 = AtomicU32::new(0);

fn entry<T: Copy>(library: &Library, name: &[u8]) -> Result<T> {
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(Error::wrap(
            "reload.not_a_project",
            "the library has no thrust_reload::export!",
        ))
}

pub(crate) fn remove_old_copies(library: &Path) {
    let folder = library.parent().and_then(|folder| fs::read_dir(folder).ok());
    for entry in folder.into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(FOLDER) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn copy(library: &Path) -> Result<PathBuf> {
    let failed = || Error::wrap("reload.copy", library.display());
    let source = library.canonicalize().map_err(failed())?;
    let folder = source.with_file_name(format!("{FOLDER}{}", process::id()));
    fs::create_dir_all(&folder).map_err(failed())?;
    let number = COPIES.fetch_add(1, Ordering::Relaxed);
    let name = source.file_name().unwrap_or_default().to_string_lossy();
    let target = folder.join(format!("{number}-{name}"));
    fs::copy(&source, &target).map_err(failed())?;
    Ok(target)
}

fn open(path: &Path) -> Result<&'static Exports> {
    let library = unsafe { Library::new(path) }.map_err(Error::wrap("reload.open", path.display()))?;
    let build: extern "C" fn() -> u64 = entry(&library, b"thrust_project_build\0")?;
    if build() != fingerprint() {
        return Err(Error::new(
            "reload.other_engine",
            "the library was built with another engine, compiler, profile or feature set. Build the host and the project with one cargo command and restart the host",
        ));
    }
    let exports: extern "C" fn() -> *const c_void = entry(&library, b"thrust_project_exports\0")?;
    let exports = unsafe { &*exports().cast::<Exports>() };
    mem::forget(library);
    Ok(exports)
}

pub(crate) fn load(library: &Path) -> Result<&'static Exports> {
    let copy = copy(library)?;
    let opened = open(&copy);
    if opened.is_err() {
        let _ = fs::remove_file(&copy);
    }
    opened
}
