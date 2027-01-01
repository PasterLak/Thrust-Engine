use crate::arguments::{Arguments, bad, file_in};
use crate::listing::Listing;
use crate::project::Project;
use crate::session::Session;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use thrust_core::{Error, Result};
use thrust_ecs::World;
use thrust_reflect::Reflect;

const MAGIC: u32 = 0x5453_5431;
const MOST_STATES: usize = 8;
const MOST_BYTES: usize = 512 << 20;
const DEFAULT_ROWS: u64 = 40;

pub(crate) struct Saved {
    pub name: String,
    pub step: u64,
    pub bytes: Vec<u8>,
}

fn compare(path: &str, old: Option<&Value>, new: Option<&Value>, found: &mut Map<String, Value>) {
    match (old, new) {
        (Some(Value::Object(old)), Some(Value::Object(new))) => {
            let names: BTreeSet<_> = old.keys().chain(new.keys()).collect();
            for name in names {
                let path = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                compare(&path, old.get(name), new.get(name), found);
            }
        }
        (old, new) if old != new => {
            found.insert(path.into(), json!([old, new]));
        }
        _ => {}
    }
}

impl<P: Project> Session<P> {
    pub(crate) fn state(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        match arguments.text("action")?.unwrap_or("hash") {
            "hash" => {
                let hash = project.world().state_hash(self.setup.registry.codecs())?;
                Ok(json!({ "step": self.step, "hash": format!("{hash:016x}") }))
            }
            "save" => self.save(project, arguments),
            "load" => self.load(project, arguments.required("name")?),
            "drop" => {
                let name = arguments.required("name")?;
                let before = self.saved.len();
                self.saved.retain(|saved| saved.name != name);
                Ok(json!({ "dropped": before - self.saved.len() }))
            }
            "list" => {
                let rows = self.saved.iter().map(
                    |saved| json!({ "name": saved.name, "step": saved.step, "bytes": saved.bytes.len() }),
                );
                Ok(json!({ "saved": rows.collect::<Vec<_>>() }))
            }
            "diff" => self.diff(project, arguments),
            "record" => self.record(project, arguments),
            "stop" => self.stop_recording(project),
            "replay" => self.replay(project, arguments),
            other => Err(bad(format_args!(
                "unknown action {other}, only hash, save, load, drop, list, diff, record, stop and replay"
            ))),
        }
    }

    pub(crate) fn save(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let name = arguments.required("name")?;
        let file = file_in(&self.setup.folder, name, "state")?;
        let codecs = self.setup.registry.codecs();
        let bytes = project.world().save(codecs)?;
        let mut answer = json!({ "name": name, "step": self.step, "bytes": bytes.len() });
        let mut note = |key: &str, value: Value| {
            if let Some(fields) = answer.as_object_mut() {
                fields.insert(key.into(), value);
            }
        };
        let unsaved = project.world().unsaved_resources(codecs);
        if !unsaved.is_empty() {
            note("not_saved", unsaved.into());
        }
        if arguments.get("file").and_then(Value::as_bool) == Some(true) {
            let mut content = Vec::with_capacity(bytes.len() + 12);
            MAGIC.encode(&mut content);
            self.step.encode(&mut content);
            content.extend_from_slice(&bytes);
            std::fs::write(&file, content).map_err(Error::wrap("agent.state", file.display()))?;
            note("file", file.display().to_string().into());
        }
        let others = self.saved.iter().filter(|saved| saved.name != name);
        let (count, held) = others.fold((0, 0), |(count, held), saved| {
            (count + 1, held + saved.bytes.len())
        });
        if count >= MOST_STATES || held + bytes.len() > MOST_BYTES {
            return Err(Error::new(
                "agent.too_many_states",
                format_args!(
                    "at most {MOST_STATES} states and {} MB are kept, drop one first",
                    MOST_BYTES >> 20
                ),
            ));
        }
        self.saved.retain(|saved| saved.name != name);
        self.saved.push(Saved {
            name: name.into(),
            step: self.step,
            bytes,
        });
        Ok(answer)
    }

    fn read_file(&self, name: &str) -> Result<(u64, Vec<u8>)> {
        let file = file_in(&self.setup.folder, name, "state")?;
        let content = std::fs::read(&file).map_err(|_| {
            let known: Vec<_> = self.saved.iter().map(|saved| saved.name.as_str()).collect();
            Error::new(
                "agent.unknown_state",
                format_args!(
                    "no state {name} in memory ({}) or at {}",
                    known.join(", "),
                    file.display()
                ),
            )
        })?;
        let mut input = content.as_slice();
        if u32::decode(&mut input)? != MAGIC {
            return Err(Error::new(
                "agent.bad_state",
                format_args!("{} is not a saved state", file.display()),
            ));
        }
        Ok((u64::decode(&mut input)?, input.to_vec()))
    }

    fn load(&mut self, project: &mut P, name: &str) -> Result<Value> {
        self.not_recording()?;
        if let Some(saved) = self.saved.iter().find(|saved| saved.name == name) {
            project.world().load(self.setup.registry.codecs(), &saved.bytes)?;
            self.step = saved.step;
            self.after_restore(project)?;
        } else {
            let (step, bytes) = self.read_file(name)?;
            self.restore_checked(project, step, &bytes)?;
        }
        Ok(json!({ "step": self.step, "running": self.running }))
    }

    fn after_restore(&mut self, project: &mut P) -> Result<()> {
        self.running = false;
        self.failure = None;
        self.debt = 0.0;
        project.restored()
    }

    pub(crate) fn restore_checked(&mut self, project: &mut P, step: u64, bytes: &[u8]) -> Result<()> {
        self.open(project, bytes)?;
        project.world().load(self.setup.registry.codecs(), bytes)?;
        self.step = step;
        self.after_restore(project)
    }

    fn open(&self, project: &mut P, bytes: &[u8]) -> Result<World> {
        let mut world = World::new(project.world().limits());
        world.load(self.setup.registry.codecs(), bytes)?;
        Ok(world)
    }

    fn open_named(&self, project: &mut P, name: &str) -> Result<World> {
        match self.saved.iter().find(|saved| saved.name == name) {
            Some(saved) => self.open(project, &saved.bytes),
            None => self.open(project, &self.read_file(name)?.1),
        }
    }

    fn diff(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let old = self.open_named(project, arguments.required("name")?)?;
        let other = arguments
            .text("other")?
            .map(|name| self.open_named(project, name))
            .transpose()?;
        let new = other.as_ref().unwrap_or(project.world());
        let limit = arguments.count("limit")?.unwrap_or(DEFAULT_ROWS) as usize;
        let mut rows = Listing::new(limit, arguments.count("bytes")?);
        let mut answer = Map::new();
        for resource in self.setup.registry.resources() {
            let mut found = Map::new();
            let values = [(resource.pick)(&old, &[]), (resource.pick)(new, &[])];
            compare(resource.name, values[0].as_ref(), values[1].as_ref(), &mut found);
            if !found.is_empty() {
                rows.push(found.into());
            }
        }
        let entities: BTreeSet<_> = old.entities().chain(new.entities()).collect();
        let (mut added, mut removed, mut changed) = (0, 0, 0);
        for entity in entities {
            let mut found = Map::new();
            match (old.contains(entity), new.contains(entity)) {
                (true, true) => {
                    for component in self.setup.registry.components() {
                        let values = [
                            (component.pick)(&old, entity, &[]),
                            (component.pick)(new, entity, &[]),
                        ];
                        compare(component.name, values[0].as_ref(), values[1].as_ref(), &mut found);
                    }
                    if found.is_empty() {
                        continue;
                    }
                    changed += 1;
                }
                (false, _) => {
                    added += 1;
                    found.insert("is".into(), "added".into());
                }
                (true, false) => {
                    removed += 1;
                    found.insert("is".into(), "removed".into());
                }
            }
            found.insert("id".into(), format!("{entity:?}").into());
            rows.push(found.into());
        }
        answer.insert("added".into(), added.into());
        answer.insert("removed".into(), removed.into());
        answer.insert("changed".into(), changed.into());
        rows.finish("rows", &mut answer);
        Ok(answer.into())
    }
}
