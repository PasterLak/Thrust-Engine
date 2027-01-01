use serde_json::Value;
use std::path::{Path, PathBuf};
use thrust_core::{Error, Result};

pub(crate) fn bad(message: impl std::fmt::Display) -> Error {
    Error::new("agent.arguments", message)
}

pub(crate) struct Arguments<'a>(pub &'a Value);

const KNOWN: [(&str, &[&str]); 7] = [
    ("info", &["what", "find", "since", "limit", "bytes"]),
    (
        "query",
        &[
            "entity", "resource", "with", "without", "where", "near", "show", "limit", "offset", "bytes",
        ],
    ),
    (
        "change",
        &[
            "spawn", "resource", "entity", "set", "remove", "parent", "despawn",
        ],
    ),
    ("time", &["action", "count", "until", "input", "seconds", "speed"]),
    (
        "see",
        &[
            "what",
            "with",
            "limit",
            "bytes",
            "name",
            "region",
            "width",
            "compare",
            "tolerance",
            "inline",
        ],
    ),
    (
        "state",
        &["action", "name", "file", "other", "count", "limit", "bytes"],
    ),
    ("quit", &[]),
];

impl<'a> Arguments<'a> {
    pub fn check_names(&self, command: &str) -> Result<()> {
        let Some((_, known)) = KNOWN.iter().find(|(name, _)| *name == command) else {
            let commands = KNOWN.map(|(name, _)| name).join(", ");
            return Err(bad(format_args!("unknown command {command}, only {commands}")));
        };
        let given = self.0.as_object().into_iter().flat_map(|fields| fields.keys());
        let strange = given
            .map(String::as_str)
            .find(|name| !matches!(*name, "do" | "id") && !known.contains(name));
        strange.map_or(Ok(()), |name| {
            Err(bad(format_args!(
                "{command} does not know {name}, only {}",
                known.join(", ")
            )))
        })
    }

    pub fn get(&self, name: &str) -> Option<&'a Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }

    pub fn text(&self, name: &str) -> Result<Option<&'a str>> {
        self.get(name)
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| bad(format_args!("{name} must be text")))
            })
            .transpose()
    }

    pub fn number(&self, name: &str) -> Result<Option<f64>> {
        self.get(name)
            .map(|value| {
                value
                    .as_f64()
                    .ok_or_else(|| bad(format_args!("{name} must be a number")))
            })
            .transpose()
    }

    pub fn count(&self, name: &str) -> Result<Option<u64>> {
        self.get(name)
            .map(|value| {
                value
                    .as_u64()
                    .ok_or_else(|| bad(format_args!("{name} must be a whole number, zero or more")))
            })
            .transpose()
    }

    pub fn texts(&self, name: &str) -> Result<Vec<&'a str>> {
        match self.get(name) {
            None => Ok(Vec::new()),
            Some(Value::String(text)) => Ok(vec![text]),
            Some(Value::Array(items)) => items
                .iter()
                .map(|item| {
                    item.as_str()
                        .ok_or_else(|| bad(format_args!("{name} must be a list of texts")))
                })
                .collect(),
            Some(_) => Err(bad(format_args!("{name} must be a list of texts"))),
        }
    }

    pub fn numbers<const N: usize>(&self, name: &str) -> Result<Option<[f32; N]>> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        let numbers: Option<Vec<f32>> = value.as_array().and_then(|items| {
            items
                .iter()
                .map(|item| item.as_f64().map(|number| number as f32))
                .collect()
        });
        numbers
            .and_then(|numbers| numbers.try_into().ok())
            .map(Some)
            .ok_or_else(|| bad(format_args!("{name} must be a list of {N} numbers")))
    }

    pub fn required(&self, name: &str) -> Result<&'a str> {
        self.text(name)?
            .ok_or_else(|| bad(format_args!("{name} is missing")))
    }
}

pub(crate) fn file_in(folder: &Path, name: &str, extension: &str) -> Result<PathBuf> {
    let allowed = |letter: char| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-';
    if name.is_empty() || name.len() > 64 || !name.chars().all(allowed) {
        return Err(bad(format_args!(
            "the name {name:?} may only use letters, digits, _ and -"
        )));
    }
    std::fs::create_dir_all(folder).map_err(Error::wrap("agent.folder", folder.display()))?;
    Ok(folder.join(name).with_extension(extension))
}
