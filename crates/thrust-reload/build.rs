use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

const SETTINGS: [&str; 5] = [
    "TARGET",
    "OPT_LEVEL",
    "DEBUG",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_CFG_PANIC",
];

fn children(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = fs::read_dir(folder)?;
    let mut paths = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort_unstable();
    Ok(paths)
}

fn hash_file(path: &Path, hasher: &mut impl Hasher) -> io::Result<()> {
    path.file_name().hash(hasher);
    fs::read(path)?.hash(hasher);
    Ok(())
}

fn hash_sources(folder: &Path, hasher: &mut impl Hasher) -> io::Result<()> {
    for path in children(folder)? {
        if path.is_dir() {
            hash_sources(&path, hasher)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            hash_file(&path, hasher)?;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let own = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let mut hasher = DefaultHasher::new();
    let mut crates = Vec::new();
    for folder in children(&own.join(".."))? {
        let (manifest, sources) = (folder.join("Cargo.toml"), folder.join("src"));
        if !manifest.is_file() || !sources.is_dir() {
            continue;
        }
        println!("cargo::rerun-if-changed={}", manifest.display());
        println!("cargo::rerun-if-changed={}", sources.display());
        hash_file(&manifest, &mut hasher)?;
        hash_sources(&sources, &mut hasher)?;
        if let Some(name) = folder.file_name().and_then(|name| name.to_str()) {
            crates.push(name.replace('-', "_"));
        }
    }
    let version = Command::new(env::var_os("RUSTC").unwrap_or_default())
        .arg("-vV")
        .output()?;
    version.stdout.hash(&mut hasher);
    for name in SETTINGS {
        env::var_os(name).hash(&mut hasher);
    }
    println!("cargo::rustc-env=THRUST_ENGINE_BUILD={:016x}", hasher.finish());
    println!("cargo::rustc-env=THRUST_ENGINE_CRATES={}", crates.join(","));
    Ok(())
}
