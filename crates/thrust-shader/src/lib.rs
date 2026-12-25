mod watch;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread};
use thrust_core::{Error, Fnv, Result};

pub use watch::{ChangedShader, ShaderWatcher};

pub struct Compiler {
    slangc: PathBuf,
    sources: PathBuf,
    cache: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Compute,
    Mesh,
    Fragment,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Compute => "compute",
            Self::Mesh => "mesh",
            Self::Fragment => "fragment",
        }
    }
}

const METAL: bool = cfg!(any(target_os = "macos", target_os = "ios"));
const EXTENSION: &str = if METAL { "metal" } else { "spv" };
const OPTIONS: &[&str] = if METAL { METAL_OPTIONS } else { VULKAN_OPTIONS };

const METAL_OPTIONS: &[&str] = &[
    "-target",
    "metal",
    "-entry",
    "main",
    "-O2",
    "-fvk-use-scalar-layout",
    "-matrix-layout-column-major",
    "-D__METAL__=1",
];

const RAY_FLAGS: &str = "raytracing::intersection_params params;";
const WHOLE_RAY_FLAGS: &str = "raytracing::intersection_params params;
    params.assume_geometry_type(raytracing::geometry_type::triangle);
    params.accept_any_intersection((flags & 0x04) != 0);";

const VULKAN_OPTIONS: &[&str] = &[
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
        })
    }

    pub fn compile(&self, name: &str, stage: Stage) -> Result<Vec<u32>> {
        let hash = hash_sources(&self.sources, name, stage)?;
        let output = self.cache.join(format!("{name}-{hash:016x}.{EXTENSION}"));
        if !output.is_file() {
            self.invoke(name, stage, &output)?;
        }
        let bytes = fs::read(&output).map_err(Error::wrap("shader.read", output.display()))?;
        if METAL {
            return self.pack(name, stage, &bytes);
        }
        Ok(bytes
            .as_chunks()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect())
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

    fn pack(&self, name: &str, stage: Stage, text: &[u8]) -> Result<Vec<u32>> {
        let source = self.sources.join(format!("{name}.slang"));
        let source = fs::read_to_string(&source).map_err(Error::wrap("shader.sources", source.display()))?;
        let size = if stage == Stage::Fragment {
            Some([0; 3])
        } else {
            group_size(&source)
        };
        let [width, height, depth] = size.ok_or_else(|| {
            Error::new(
                "shader.group",
                format!("{name} has no numthreads with three numbers"),
            )
        })?;
        let mut text = complete_flags(&String::from_utf8_lossy(text)).into_bytes();
        let bytes = text.len();
        text.resize(bytes.next_multiple_of(4), 0);
        let words = text.as_chunks().0.iter().map(|word| u32::from_ne_bytes(*word));
        Ok([width, height, depth, bytes as u32]
            .into_iter()
            .chain(words)
            .collect())
    }

    fn invoke(&self, name: &str, stage: Stage, output: &Path) -> Result<()> {
        let source = self.sources.join(format!("{name}.slang"));
        let partial = output.with_extension(format!("{}.partial.{EXTENSION}", std::process::id()));
        let result = Command::new(&self.slangc)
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
        let moved = fs::rename(&partial, output);
        if moved.is_err() && output.is_file() {
            let _ = fs::remove_file(&partial);
            return Ok(());
        }
        moved.map_err(Error::wrap("shader.cache", output.display()))
    }
}

fn complete_flags(text: &str) -> String {
    text.replacen(RAY_FLAGS, WHOLE_RAY_FLAGS, 1)
}

fn group_size(source: &str) -> Option<[u32; 3]> {
    let (_, rest) = source.split_once("[numthreads(")?;
    let (inside, _) = rest.split_once(')')?;
    let mut sizes = inside.split(',').map(|size| size.trim().parse().ok());
    let group = [sizes.next()??, sizes.next()??, sizes.next()??];
    sizes.next().is_none().then_some(group)
}

fn includes(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("#include"))
        .filter_map(|rest| rest.split('"').nth(1))
}

fn hash_sources(folder: &Path, name: &str, stage: Stage) -> Result<u64> {
    let mut hash = Fnv::default().write(stage.name().as_bytes());
    for option in OPTIONS {
        hash = hash.write(option.as_bytes());
    }
    let mut names = vec![format!("{name}.slang")];
    let mut next = 0;
    while next < names.len() {
        let path = folder.join(&names[next]);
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
    fn the_group_size_is_read_from_the_source() {
        let text = "[shader(\"compute\")]\n[numthreads(8, 4, 1)]\nvoid main() {}";
        assert_eq!(group_size(text), Some([8, 4, 1]));
        assert_eq!(group_size("[numthreads(8, 4)]"), None);
        assert_eq!(group_size("void main() {}"), None);
    }

    #[test]
    fn a_shader_depends_only_on_the_files_it_includes() {
        let folder = env::temp_dir().join(format!("thrust-shader-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write("a.slang", "#include \"shared.slang\"\n");
        write("b.slang", "float x;\n");
        write("shared.slang", "#include \"a.slang\"\nfloat y;\n");
        let before = ["a", "b"].map(|name| hash_sources(&folder, name, Stage::Compute).unwrap());
        write("shared.slang", "float z;\n");
        let after = ["a", "b"].map(|name| hash_sources(&folder, name, Stage::Compute).unwrap());
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1], after[1]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
