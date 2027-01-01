use crate::arguments::{Arguments, bad};
use crate::listing::Listing;
use crate::numbers::each_broken;
use crate::project::Project;
use crate::session::Session;
use serde_json::{Map, Value, json};
use thrust_core::{Error, EventLog, MemoryKind, MemoryRow, Result};
use thrust_reflect::{Reflect, short_name};

const DEFAULT_EVENTS: u64 = 20;
const DEFAULT_BROKEN: u64 = 20;
const NOTE_BYTES: usize = 900;

impl<P: Project> Session<P> {
    pub(crate) fn info(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        match arguments.text("what")?.unwrap_or("catalogue") {
            "catalogue" => self.catalogue(project, arguments),
            "stats" => Ok(self.stats(project)),
            "memory" => Ok(self.owners(project, arguments.count("bytes")?)),
            "events" => events(project, arguments),
            "broken" => self.broken(project, arguments),
            other => Err(bad(format_args!(
                "unknown topic {other}, only catalogue, stats, memory, events and broken"
            ))),
        }
    }

    fn catalogue(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let part = arguments.text("find")?.unwrap_or("").to_lowercase();
        let wanted = |name: &str| name.to_lowercase().contains(&part);
        let bytes = arguments.count("bytes")?;
        let systems = project.systems();
        let scene = self.scene(project);
        let mut components = Listing::new(usize::MAX, bytes);
        for component in scene.setup.registry.components() {
            if !wanted(component.name) {
                continue;
            }
            let count = scene
                .world
                .entities()
                .filter(|&entity| (component.has)(scene.world, entity))
                .count();
            let text = format!(
                "{} {}, {} B, {count} entities",
                component.name,
                (component.kind)(),
                component.size
            );
            components.push(text.into());
        }
        let mut answer = Map::new();
        answer.insert("project".into(), scene.setup.name.as_str().into());
        answer.insert("input".into(), P::Input::kind().into());
        answer.insert("step_seconds".into(), scene.setup.step_seconds.show());
        components.finish("components", &mut answer);
        let resources: Vec<Value> = scene
            .setup
            .registry
            .resources()
            .iter()
            .filter(|resource| wanted(resource.name))
            .map(|resource| format!("{} {}", resource.name, (resource.kind)()).into())
            .collect();
        answer.insert("resources".into(), resources.into());
        let (known, strange): (Vec<_>, Vec<_>) = scene
            .setup
            .notes
            .iter()
            .filter(|(path, _)| wanted(path))
            .partition(|(path, _)| scene.setup.has_path(path));
        if !known.is_empty() {
            let mut notes = Map::new();
            let mut room = bytes.map_or(NOTE_BYTES, |bytes| bytes as usize);
            for (path, note) in &known {
                let size = path.len() + note.len() + 6;
                if size > room {
                    break;
                }
                room -= size;
                notes.insert((*path).into(), (*note).into());
            }
            if notes.len() < known.len() {
                answer.insert("more_notes".into(), (known.len() - notes.len()).into());
            }
            answer.insert("notes".into(), notes.into());
        }
        if !strange.is_empty() {
            let paths: Vec<_> = strange.iter().map(|(path, _)| *path).collect();
            answer.insert("notes_without_a_field".into(), paths.into());
        }
        let hidden: Vec<_> = scene
            .world
            .unsaved_resources(scene.setup.registry.codecs())
            .into_iter()
            .map(short_name)
            .filter(|name| wanted(name))
            .collect();
        if !hidden.is_empty() {
            answer.insert("not_registered".into(), hidden.into());
        }
        let systems: Vec<_> = systems
            .into_iter()
            .map(short_name)
            .filter(|name| wanted(name))
            .collect();
        answer.insert("systems".into(), systems.into());
        Ok(answer.into())
    }

    fn stats(&mut self, project: &mut P) -> Value {
        let measures: Map<_, _> = project
            .measures()
            .into_iter()
            .map(|(name, value)| (name.into(), value.show()))
            .collect();
        let world = project.world();
        let memory = world.memory();
        json!({
            "step": self.step,
            "running": self.running,
            "entities": world.len(),
            "step_milliseconds": self.timings.show(),
            "world_bytes": memory.chunk_bytes + memory.entity_bytes + memory.sparse_bytes,
            "world_chunk_peak_bytes": memory.chunk_peak_bytes,
            "saved_state_bytes": self.saved.iter().map(|saved| saved.bytes.len()).sum::<usize>(),
            "measures": measures,
        })
    }

    fn broken(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let limit = arguments.count("limit")?.unwrap_or(DEFAULT_BROKEN) as usize;
        let mut rows = Listing::new(limit, arguments.count("bytes")?);
        each_broken(&self.scene(project), |owner, path| {
            let mut row = json!({ "path": path });
            if let Some(entity) = owner {
                row["id"] = format!("{entity:?}").into();
            }
            rows.push(row);
            Ok(())
        })?;
        let mut answer = Map::new();
        answer.insert("step".into(), self.step.into());
        rows.finish("broken", &mut answer);
        Ok(answer.into())
    }

    fn owners(&mut self, project: &mut P, bytes: Option<u64>) -> Value {
        self.memory.begin();
        project.world().report(&mut self.memory);
        let saved = self.saved.iter().map(|saved| saved.bytes.len()).sum();
        self.memory.add("saved states", MemoryKind::Ram, saved);
        project.memory(&mut self.memory);
        self.memory.finish();
        let mut rows: Vec<_> = self.memory.rows().to_vec();
        rows.sort_by_key(|row| std::cmp::Reverse((row.grown, row.bytes)));
        let mut owners = Listing::new(usize::MAX, bytes);
        for row in &rows {
            owners.push(owner(row));
        }
        let mut answer = Map::new();
        answer.insert("step".into(), self.step.into());
        answer.insert("ram".into(), self.memory.total(MemoryKind::Ram).into());
        answer.insert("vram".into(), self.memory.total(MemoryKind::Vram).into());
        owners.finish("owners", &mut answer);
        answer.into()
    }
}

fn owner(row: &MemoryRow) -> Value {
    let kind = match row.kind {
        MemoryKind::Ram => "ram",
        MemoryKind::Vram => "vram",
    };
    let mut answer = json!({
        "owner": row.owner,
        "kind": kind,
        "bytes": row.bytes,
        "peak": row.peak,
        "grown": row.grown,
    });
    if let (Some(fields), Some(limit)) = (answer.as_object_mut(), row.limit) {
        fields.insert("limit".into(), limit.into());
        fields.insert("over".into(), row.is_over().into());
    }
    answer
}

fn events<P: Project>(project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
    let since = arguments.count("since")?.unwrap_or(0);
    let limit = arguments.count("limit")?.unwrap_or(DEFAULT_EVENTS) as usize;
    let world = project.world();
    let log = world.resource::<EventLog>().ok_or_else(|| {
        Error::new(
            "agent.no_events",
            "this project keeps no events, insert thrust_core::EventLog as a resource",
        )
    })?;
    let mut rows = Listing::new(limit, arguments.count("bytes")?);
    let mut cursor = since;
    for event in log.since(since) {
        if rows.is_full() {
            rows.skip();
            continue;
        }
        let mut row = json!({ "step": event.last_step, "code": event.code, "text": event.text });
        if let (Some(fields), true) = (row.as_object_mut(), event.count > 1) {
            fields.insert("count".into(), event.count.into());
            fields.insert("first_step".into(), event.first_step.into());
        }
        if rows.push(row) {
            cursor = event.cursor;
        }
    }
    let mut answer = Map::new();
    rows.finish("events", &mut answer);
    answer.insert("cursor".into(), cursor.into());
    Ok(answer.into())
}
