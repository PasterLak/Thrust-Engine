use crate::{Compiler, Stage, hash_sources};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};
use std::{fs, mem};
use thrust_core::{Error, Result};

const INTERVAL: Duration = Duration::from_millis(100);

type Outcome = Result<Vec<ChangedShader>>;
type Stamps = Vec<(std::ffi::OsString, SystemTime, u64)>;

pub struct ChangedShader {
    pub index: usize,
    pub code: Vec<u32>,
}

pub struct ShaderWatcher {
    outcomes: Receiver<Outcome>,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

struct Watch {
    compiler: Compiler,
    shaders: Vec<(&'static str, Stage)>,
    loaded: Vec<u64>,
    failed: bool,
}

fn stamps(folder: &Path) -> Stamps {
    let mut stamps: Stamps = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let data = entry.metadata().ok()?;
            Some((entry.file_name(), data.modified().ok()?, data.len()))
        })
        .collect();
    stamps.sort_unstable();
    stamps
}

fn hashes(folder: &Path, shaders: &[(&'static str, Stage)]) -> Result<Vec<u64>> {
    shaders
        .iter()
        .map(|(name, stage)| hash_sources(folder, name, *stage))
        .collect()
}

impl Watch {
    fn check(&mut self) -> Outcome {
        let hashes = hashes(&self.compiler.sources, &self.shaders)?;
        let changed: Vec<_> = (0..hashes.len())
            .filter(|&index| hashes[index] != self.loaded[index])
            .collect();
        let wanted: Vec<_> = changed.iter().map(|&index| self.shaders[index]).collect();
        let codes = self.compiler.compile_all(&wanted)?;
        self.loaded = hashes;
        Ok(changed
            .into_iter()
            .zip(codes)
            .map(|(index, code)| ChangedShader { index, code })
            .collect())
    }

    fn run(mut self, outcomes: &Sender<Outcome>, stop: &Receiver<()>) {
        let mut checked = Stamps::new();
        let mut seen = Stamps::new();
        while stop.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
            let now = stamps(&self.compiler.sources);
            let settled = now == seen;
            seen = now;
            if !settled || seen == checked {
                continue;
            }
            checked.clone_from(&seen);
            let outcome = self.check();
            let recovered = mem::replace(&mut self.failed, outcome.is_err());
            let silent = outcome.as_ref().is_ok_and(Vec::is_empty) && !recovered;
            if !silent && outcomes.send(outcome).is_err() {
                return;
            }
        }
    }
}

impl Compiler {
    pub fn watch(self, loaded_from: &Path, shaders: Vec<(&'static str, Stage)>) -> Result<ShaderWatcher> {
        let watch = Watch {
            loaded: hashes(loaded_from, &shaders)?,
            compiler: self,
            shaders,
            failed: false,
        };
        let (sender, outcomes) = channel();
        let (stop, stopped) = channel();
        let thread = thread::Builder::new()
            .name("thrust-shaders".into())
            .spawn(move || watch.run(&sender, &stopped))
            .map_err(Error::wrap("shader.thread", "shader watcher"))?;
        Ok(ShaderWatcher {
            outcomes,
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl ShaderWatcher {
    pub fn poll(&self) -> Option<Outcome> {
        self.outcomes.try_recv().ok()
    }
}

impl Drop for ShaderWatcher {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::METAL;
    use std::process::Command;
    use std::time::Instant;

    fn next(watcher: &ShaderWatcher) -> Outcome {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if let Some(outcome) = watcher.poll() {
                return outcome;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the watcher stayed silent");
    }

    #[test]
    fn edits_and_mistakes_are_reported_once() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let folder = std::env::temp_dir().join(format!("thrust-watch-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, body: &str| {
            let text = format!("[shader(\"compute\")]\n[numthreads(1, 1, 1)]\nvoid main() {{ {body} }}\n");
            fs::write(folder.join(name), text).unwrap();
        };
        write("a.slang", "");
        write("b.slang", "");
        let shaders = vec![("a", Stage::Compute), ("b", Stage::Compute)];
        let compiler = Compiler::new(&root, &folder).unwrap();
        if Command::new(&compiler.slangc).arg("-version").output().is_err() {
            return;
        }
        let watcher = compiler.watch(&folder, shaders).unwrap();
        write("b.slang", "int x = 1; if (x > 2) return;");
        let changed = next(&watcher).unwrap();
        assert_eq!(changed.iter().map(|change| change.index).collect::<Vec<_>>(), [1]);
        let first = if METAL { 1 } else { 0x0723_0203 };
        assert_eq!(changed[0].code[0], first);
        write("a.slang", "int x = missing;");
        assert_eq!(next(&watcher).err().unwrap().code, "shader.compile");
        thread::sleep(INTERVAL * 4);
        assert!(watcher.poll().is_none());
        write("a.slang", "");
        assert!(next(&watcher).unwrap().is_empty());
        drop(watcher);
        fs::remove_dir_all(&folder).unwrap();
    }
}
