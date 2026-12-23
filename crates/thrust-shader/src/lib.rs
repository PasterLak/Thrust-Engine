use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, thread};
use thrust_core::{Error, Fnv, Result};

pub struct Compiler {
    slangc: PathBuf,
    sources: PathBuf,
    cache: PathBuf,
}

const OPTIONS: &[&str] = &[
    "-target",
    "spirv",
    "-profile",
    "spirv_1_5",
    "-entry",
    "main",
    "-stage",
    "compute",
    "-O2",
    "-fvk-use-scalar-layout",
    "-default-image-format-unknown",
];

impl Compiler {
    pub fn new(root: &Path, sources: &Path) -> Result<Self> {
        let name = if cfg!(windows) { "slangc.exe" } else { "slangc" };
        let bundled = root.join("third_party/sdk/vulkan/Bin").join(name);
        let slangc = if bundled.is_file() {
            bundled
        } else {
            env::var_os("VULKAN_SDK")
                .map(|sdk| PathBuf::from(sdk).join("Bin").join(name))
                .unwrap_or(name.into())
        };
        let cache = root.join(".cache/shaders");
        fs::create_dir_all(&cache).map_err(Error::wrap("shader.cache", cache.display()))?;
        Ok(Self {
            slangc,
            sources: sources.to_owned(),
            cache,
        })
    }

    pub fn compile(&self, name: &str) -> Result<Vec<u32>> {
        let hash = hash_sources(&self.sources, name)?;
        let output = self.cache.join(format!("{name}-{hash:016x}.spv"));
        if !output.is_file() {
            self.invoke(name, &output)?;
        }
        let bytes = fs::read(&output).map_err(Error::wrap("shader.read", output.display()))?;
        Ok(bytes
            .as_chunks()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect())
    }

    pub fn compile_all(&self, names: &[&str]) -> Result<Vec<Vec<u32>>> {
        thread::scope(|scope| {
            let jobs: Vec<_> = names
                .iter()
                .map(|name| scope.spawn(|| self.compile(name)))
                .collect();
            jobs.into_iter()
                .map(|job| {
                    job.join()
                        .unwrap_or_else(|_| Err(Error::new("shader.thread", "compiler thread failed")))
                })
                .collect()
        })
    }

    fn invoke(&self, name: &str, output: &Path) -> Result<()> {
        let source = self.sources.join(format!("{name}.slang"));
        let partial = output.with_extension("partial.spv");
        let result = Command::new(&self.slangc)
            .arg(&source)
            .args(OPTIONS)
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
        fs::rename(&partial, output).map_err(Error::wrap("shader.cache", output.display()))
    }
}

fn includes(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("#include"))
        .filter_map(|rest| rest.split('"').nth(1))
}

fn hash_sources(folder: &Path, name: &str) -> Result<u64> {
    let mut hash = Fnv::default();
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
    fn a_shader_depends_only_on_the_files_it_includes() {
        let folder = env::temp_dir().join(format!("thrust-shader-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write("a.slang", "#include \"shared.slang\"\n");
        write("b.slang", "float x;\n");
        write("shared.slang", "#include \"a.slang\"\nfloat y;\n");
        let before = ["a", "b"].map(|name| hash_sources(&folder, name).unwrap());
        write("shared.slang", "float z;\n");
        let after = ["a", "b"].map(|name| hash_sources(&folder, name).unwrap());
        assert_ne!(before[0], after[0]);
        assert_eq!(before[1], after[1]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
