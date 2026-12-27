mod frozen;
mod watch;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread};
use thrust_core::{Error, Fnv, Result};

pub use frozen::Frozen;
pub use watch::{ChangedShader, ShaderWatcher};

pub struct Compiler {
    slangc: PathBuf,
    sources: PathBuf,
    cache: PathBuf,
    addition: Option<Addition>,
    frozen: Frozen,
}

struct Addition {
    folder: PathBuf,
    define: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Compute,
    Mesh,
    Vertex,
    Fragment,
    Launch,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Compute => "compute",
            Self::Mesh => "mesh",
            Self::Vertex => "vertex",
            Self::Fragment => "fragment",
            Self::Launch => "raygeneration",
        }
    }
}

const OPTIONS: &[&str] = &[
    "-target",
    "spirv",
    "-profile",
    "spirv_1_5",
    "-entry",
    "main",
    "-O2",
    "-fvk-use-scalar-layout",
    "-default-image-format-unknown",
];

const COMPILER: &str = if cfg!(windows) { "slangc.exe" } else { "slangc" };
const FOLDERS: &[&str] = if cfg!(windows) {
    &["Bin"]
} else {
    &["bin", "x86_64/bin"]
};

fn find_compiler(sdk: &Path) -> Option<PathBuf> {
    FOLDERS
        .iter()
        .map(|folder| sdk.join(folder).join(COMPILER))
        .find(|path| path.is_file())
}

const MOST_COMPILERS: usize = 8;
const MOST_KEPT: usize = 24;

impl Compiler {
    pub fn new(root: &Path, sources: &Path) -> Result<Self> {
        let bundled = Some(root.join("third_party/sdk/vulkan"));
        let slangc = bundled
            .into_iter()
            .chain(env::var_os("VULKAN_SDK").map(PathBuf::from))
            .find_map(|sdk| find_compiler(&sdk))
            .unwrap_or(COMPILER.into());
        let cache = root.join(".cache/shaders");
        fs::create_dir_all(&cache).map_err(Error::wrap("shader.cache", cache.display()))?;
        Ok(Self {
            slangc,
            sources: sources.to_owned(),
            cache,
            addition: None,
            frozen: Frozen::default(),
        })
    }

    #[must_use]
    pub fn with_frozen(mut self, frozen: Frozen) -> Self {
        self.frozen = frozen;
        self
    }

    pub fn with_addition(mut self, define: &'static str, file: &str, text: &str) -> Result<Self> {
        let hash = Fnv::default()
            .write(file.as_bytes())
            .write(text.as_bytes())
            .finish();
        let folder = self.cache.join(format!("own-{hash:016x}"));
        fs::create_dir_all(&folder).map_err(Error::wrap("shader.cache", folder.display()))?;
        let path = folder.join(file);
        if !fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
            fs::write(&path, text).map_err(Error::wrap("shader.cache", path.display()))?;
        }
        self.addition = Some(Addition { folder, define });
        Ok(self)
    }

    fn added(&self) -> Option<&Path> {
        self.addition.as_ref().map(|addition| addition.folder.as_path())
    }

    pub fn compile(&self, name: &str, stage: Stage) -> Result<Vec<u32>> {
        let hash = hash_sources(&self.sources, self.added(), name, stage)?;
        let output = self.cache.join(format!("{name}-{hash:016x}.spv"));
        if self.frozen.is_empty() {
            return self.whole(name, stage, &output);
        }
        let short = self
            .cache
            .join(format!("{name}-{hash:016x}-{:016x}.spv", self.frozen.mark()));
        if short.is_file() {
            return read(&short);
        }
        let code = self.frozen.apply(&self.whole(name, stage, &output)?);
        let own = |part: &str| short.with_extension(format!("{}.{part}.spv", std::process::id()));
        let (fixed, partial) = (own("fixed"), own("partial"));
        let bytes: Vec<u8> = code.iter().flat_map(|word| word.to_le_bytes()).collect();
        fs::write(&fixed, bytes).map_err(Error::wrap("shader.cache", fixed.display()))?;
        let is_cut = frozen::cut(&self.slangc, &fixed, &partial);
        let _ = fs::remove_file(&fixed);
        if !is_cut {
            return Ok(code);
        }
        settle(&partial, &short)?;
        read(&short)
    }

    fn whole(&self, name: &str, stage: Stage, output: &Path) -> Result<Vec<u32>> {
        if !output.is_file() {
            self.invoke(name, stage, output)?;
            forget_old(&self.cache, name);
        }
        read(output)
    }

    pub fn compile_all(&self, shaders: &[(&str, Stage)]) -> Result<Vec<Vec<u32>>> {
        let next = AtomicUsize::new(0);
        let work = || -> Result<Vec<(usize, Vec<u32>)>> {
            let mut done = Vec::new();
            while let Some((index, (name, stage))) = {
                let index = next.fetch_add(1, Ordering::Relaxed);
                shaders.get(index).map(|shader| (index, *shader))
            } {
                done.push((index, self.compile(name, stage)?));
            }
            Ok(done)
        };
        let workers = thread::available_parallelism()
            .map_or(4, usize::from)
            .min(MOST_COMPILERS);
        let mut codes = vec![Vec::new(); shaders.len()];
        thread::scope(|scope| {
            let jobs: Vec<_> = (0..workers.min(shaders.len()))
                .map(|_| scope.spawn(work))
                .collect();
            for job in jobs {
                let done = job
                    .join()
                    .unwrap_or_else(|_| Err(Error::new("shader.thread", "compiler thread failed")))?;
                for (index, code) in done {
                    codes[index] = code;
                }
            }
            Ok(codes)
        })
    }

    fn invoke(&self, name: &str, stage: Stage, output: &Path) -> Result<()> {
        let source = self.sources.join(format!("{name}.slang"));
        let partial = output.with_extension(format!("{}.partial.spv", std::process::id()));
        let mut command = Command::new(&self.slangc);
        if let Some(Addition { folder, define }) = &self.addition {
            command.arg(format!("-D{define}")).arg("-I").arg(folder);
        }
        let result = command
            .arg(&source)
            .args(OPTIONS)
            .args(["-stage", stage.name()])
            .arg("-I")
            .arg(&self.sources)
            .arg("-o")
            .arg(&partial)
            .output()
            .map_err(Error::wrap("shader.compiler", self.slangc.display()))?;
        if !result.status.success() {
            return Err(Error::new(
                "shader.compile",
                String::from_utf8_lossy(&result.stderr),
            ));
        }
        settle(&partial, output)
    }
}

fn read(path: &Path) -> Result<Vec<u32>> {
    let bytes = fs::read(path).map_err(Error::wrap("shader.read", path.display()))?;
    let (words, _) = bytes.as_chunks();
    Ok(words.iter().map(|word| u32::from_le_bytes(*word)).collect())
}

fn settle(partial: &Path, output: &Path) -> Result<()> {
    let moved = fs::rename(partial, output);
    if moved.is_err() && output.is_file() {
        let _ = fs::remove_file(partial);
        return Ok(());
    }
    moved.map_err(Error::wrap("shader.cache", output.display()))
}

fn forget_old(cache: &Path, name: &str) {
    let Ok(files) = fs::read_dir(cache) else {
        return;
    };
    let is_own = |file: &str| {
        let rest = file.strip_prefix(name).and_then(|rest| rest.strip_prefix('-'));
        rest.is_some_and(|rest| {
            rest.ends_with(".spv") && rest.as_bytes()[..rest.len() - 4].iter().all(is_mark)
        })
    };
    let mut kept: Vec<_> = files
        .flatten()
        .filter(|file| file.file_name().to_str().is_some_and(is_own))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .collect();
    kept.sort_unstable();
    for (_, path) in kept.iter().rev().skip(MOST_KEPT) {
        let _ = fs::remove_file(path);
    }
}

fn is_mark(letter: &u8) -> bool {
    letter.is_ascii_hexdigit() || *letter == b'-'
}

fn includes(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("#include"))
        .filter_map(|rest| rest.split('"').nth(1))
}

fn hash_sources(folder: &Path, added: Option<&Path>, name: &str, stage: Stage) -> Result<u64> {
    let mut hash = Fnv::default().write(stage.name().as_bytes());
    for option in OPTIONS {
        hash = hash.write(option.as_bytes());
    }
    let mut names = vec![format!("{name}.slang")];
    let mut next = 0;
    while next < names.len() {
        let path = folder.join(&names[next]);
        if !path.is_file() && next > 0 {
            if let Some(path) = added.map(|added| added.join(&names[next])) {
                let text = fs::read(&path).map_err(Error::wrap("shader.sources", path.display()))?;
                hash = hash.write(&text);
            }
            next += 1;
            continue;
        }
        let text = fs::read_to_string(&path).map_err(Error::wrap("shader.sources", path.display()))?;
        hash = hash.write(text.as_bytes());
        for found in includes(&text) {
            if !names.iter().any(|known| known == found) {
                names.push(found.to_owned());
            }
        }
        next += 1;
    }
    Ok(hash.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compiler_is_found_inside_an_sdk_folder() {
        let sdk = env::temp_dir().join(format!("thrust-sdk-{}", std::process::id()));
        assert_eq!(find_compiler(&sdk), None);
        for folder in FOLDERS {
            let folder = sdk.join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(COMPILER), "").unwrap();
            assert_eq!(find_compiler(&sdk), Some(folder.join(COMPILER)));
            fs::remove_dir_all(&sdk).unwrap();
        }
    }

    #[test]
    fn only_the_newest_results_of_a_shader_are_kept() {
        let cache = env::temp_dir().join(format!("thrust-kept-{}", std::process::id()));
        fs::create_dir_all(&cache).unwrap();
        for index in 0..MOST_KEPT + 6 {
            fs::write(cache.join(format!("sky-{index:016x}.spv")), "").unwrap();
        }
        fs::write(cache.join("sky_map-0000000000000001.spv"), "").unwrap();
        forget_old(&cache, "sky");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), MOST_KEPT + 1);
        assert!(cache.join("sky_map-0000000000000001.spv").is_file());
        fs::remove_dir_all(&cache).unwrap();
    }

    #[test]
    fn a_shader_depends_only_on_the_files_it_includes() {
        let folder = env::temp_dir().join(format!("thrust-shader-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write("a.slang", "#include \"shared.slang\"\n");
        write("b.slang", "float x;\n");
        write("shared.slang", "#include \"a.slang\"\nfloat y;\n");
        let before = ["a", "b"].map(|name| hash_sources(&folder, None, name, Stage::Compute).unwrap());
        write("shared.slang", "float z;\n");
        let after = ["a", "b"].map(|name| hash_sources(&folder, None, name, Stage::Compute).unwrap());
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1], after[1]);
        write("a.slang", "#include \"added.slang\"\n");
        let added = folder.join("added");
        fs::create_dir_all(&added).unwrap();
        let with = |text: &str| {
            fs::write(added.join("added.slang"), text).unwrap();
            ["a", "b"].map(|name| hash_sources(&folder, Some(&added), name, Stage::Compute).unwrap())
        };
        let (first, second) = (with("float x;\n"), with("float y;\n"));
        assert_ne!(first[0], second[0]);
        assert_eq!(first[1], second[1]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
