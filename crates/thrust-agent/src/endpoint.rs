use serde_json::{Value, json};
use std::collections::hash_map::RandomState;
use std::fs::OpenOptions;
use std::hash::BuildHasher;
use std::io::Write;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

pub const ENDPOINT_VARIABLE: &str = "THRUST_AGENT";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub project: String,
    pub port: u16,
    pub token: String,
    pub process: u32,
}

pub fn endpoint_folder() -> PathBuf {
    std::env::temp_dir().join("thrust-agent")
}

pub(crate) fn new_token() -> String {
    let words = [0u8, 1].map(|word| RandomState::new().hash_one(word));
    format!("{:016x}{:016x}", words[0], words[1])
}

impl Endpoint {
    pub(crate) fn place(project: &str) -> PathBuf {
        std::env::var_os(ENDPOINT_VARIABLE).map_or_else(
            || {
                let name: String = project
                    .chars()
                    .map(|letter| {
                        if letter.is_ascii_alphanumeric() {
                            letter
                        } else {
                            '_'
                        }
                    })
                    .collect();
                endpoint_folder().join(format!("{name}-{}.json", std::process::id()))
            },
            PathBuf::from,
        )
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        let failed = || Error::wrap("agent.endpoint", path.display());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(failed())?;
        }
        let partial = path.with_extension("partial");
        let _ = std::fs::remove_file(&partial);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let content = json!({
            "project": self.project,
            "port": self.port,
            "token": self.token,
            "process": self.process,
        });
        let mut file = options.open(&partial).map_err(failed())?;
        file.write_all(content.to_string().as_bytes()).map_err(failed())?;
        drop(file);
        std::fs::rename(&partial, path).map_err(failed())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let content = std::fs::read(path).map_err(Error::wrap("agent.endpoint", path.display()))?;
        let value: Value =
            serde_json::from_slice(&content).map_err(Error::wrap("agent.endpoint", path.display()))?;
        let number = |name: &str| value.get(name).and_then(Value::as_u64);
        let text = |name: &str| value.get(name).and_then(Value::as_str).map(String::from);
        let read = || {
            Some(Self {
                project: text("project")?,
                port: number("port")?.try_into().ok()?,
                token: text("token")?,
                process: number("process")?.try_into().ok()?,
            })
        };
        read().ok_or_else(|| {
            Error::new(
                "agent.endpoint",
                format_args!("{} does not describe a running project", path.display()),
            )
        })
    }
}
