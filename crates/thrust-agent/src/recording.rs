use crate::arguments::{Arguments, bad, file_in};
use crate::project::Project;
use crate::session::Session;
use serde_json::{Value, json};
use thrust_core::{Error, Result};
use thrust_reflect::Reflect;

const MAGIC: u32 = 0x5452_4331;
const STEPS: u8 = 1;
const EDIT: u8 = 2;
const HASH: u8 = 3;
const HASH_INTERVAL: u64 = 64;
const LARGEST: usize = 64 << 20;

pub(crate) struct Recorder {
    name: String,
    start: u64,
    snapshot: Vec<u8>,
    entries: Vec<u8>,
    input: Vec<u8>,
    repeated: u32,
    scratch: Vec<u8>,
}

fn damaged() -> Error {
    Error::new("agent.bad_recording", "the recording is damaged")
}

fn take_bytes<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let length = u64::decode(input)?;
    usize::try_from(length)
        .ok()
        .and_then(|length| input.split_off(..length))
        .ok_or_else(damaged)
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    (bytes.len() as u64).encode(out);
    out.extend_from_slice(bytes);
}

impl Recorder {
    fn close_run(&mut self) {
        if self.repeated > 0 {
            self.entries.push(STEPS);
            self.repeated.encode(&mut self.entries);
            put_bytes(&mut self.entries, &self.input);
            self.repeated = 0;
        }
    }

    fn step(&mut self, input: &impl Reflect) {
        self.scratch.clear();
        input.encode(&mut self.scratch);
        if self.scratch != self.input {
            self.close_run();
            std::mem::swap(&mut self.scratch, &mut self.input);
        }
        self.repeated += 1;
    }

    fn edit(&mut self, request: &Value) {
        self.close_run();
        self.entries.push(EDIT);
        put_bytes(&mut self.entries, request.to_string().as_bytes());
    }

    fn hash(&mut self, hash: u64) {
        self.close_run();
        self.entries.push(HASH);
        hash.encode(&mut self.entries);
    }
}

struct Replay {
    limit: u64,
    good_until: u64,
    diverged_by: Option<u64>,
}

impl<P: Project> Session<P> {
    fn hash(&self, project: &mut P) -> Result<u64> {
        project.world().state_hash(self.setup.registry.codecs())
    }

    pub(crate) fn not_recording(&self) -> Result<()> {
        if let Some(recorder) = &self.recorder {
            return Err(Error::new(
                "agent.recording",
                format_args!("stop the recording {} first", recorder.name),
            ));
        }
        Ok(())
    }

    pub(crate) fn record(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        self.not_recording()?;
        let name = arguments.required("name")?;
        file_in(&self.setup.folder, name, "recording")?;
        let snapshot = project.world().save(self.setup.registry.codecs())?;
        project.world().load(self.setup.registry.codecs(), &snapshot)?;
        project.restored()?;
        self.recorder = Some(Recorder {
            name: name.into(),
            start: self.step,
            snapshot,
            entries: Vec::new(),
            input: Vec::new(),
            repeated: 0,
            scratch: Vec::new(),
        });
        Ok(json!({ "recording": name, "step": self.step }))
    }

    pub(crate) fn record_input(&mut self, input: &P::Input) {
        if let Some(recorder) = &mut self.recorder {
            recorder.step(input);
        }
    }

    pub(crate) fn record_hash(&mut self, project: &mut P) -> Result<()> {
        let Some(recorder) = &self.recorder else {
            return Ok(());
        };
        if (self.step - recorder.start).is_multiple_of(HASH_INTERVAL) {
            let hash = self.hash(project)?;
            if let Some(recorder) = &mut self.recorder {
                recorder.hash(hash);
                if recorder.entries.len() > LARGEST {
                    self.stop_recording(project)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn record_edit(&mut self, request: &Value) {
        if let Some(recorder) = &mut self.recorder {
            recorder.edit(request);
        }
    }

    pub(crate) fn stop_recording(&mut self, project: &mut P) -> Result<Value> {
        let hash = self.hash(project)?;
        let mut recorder = self
            .recorder
            .take()
            .ok_or_else(|| Error::new("agent.not_recording", "nothing is being recorded"))?;
        recorder.hash(hash);
        let mut bytes = Vec::with_capacity(recorder.snapshot.len() + recorder.entries.len() + 24);
        MAGIC.encode(&mut bytes);
        recorder.start.encode(&mut bytes);
        put_bytes(&mut bytes, &recorder.snapshot);
        bytes.extend_from_slice(&recorder.entries);
        let file = file_in(&self.setup.folder, &recorder.name, "recording")?;
        std::fs::write(&file, &bytes).map_err(Error::wrap("agent.recording", file.display()))?;
        Ok(json!({
            "file": file.display().to_string(),
            "steps": self.step - recorder.start,
            "bytes": bytes.len(),
            "hash": format!("{hash:016x}"),
        }))
    }

    pub(crate) fn replay(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        self.not_recording()?;
        let name = arguments.required("name")?;
        let file = file_in(&self.setup.folder, name, "recording")?;
        let bytes = std::fs::read(&file).map_err(Error::wrap("agent.recording", file.display()))?;
        let mut input = bytes.as_slice();
        if u32::decode(&mut input)? != MAGIC {
            return Err(damaged());
        }
        let start = u64::decode(&mut input)?;
        let snapshot = take_bytes(&mut input)?;
        self.restore_checked(project, start, snapshot)?;
        let mut replay = Replay {
            limit: arguments.count("count")?.unwrap_or(u64::MAX),
            good_until: start,
            diverged_by: None,
        };
        let mut failure = None;
        while !input.is_empty() && replay.diverged_by.is_none() && replay.limit > 0 {
            if let Err(error) = self.replay_entry(project, &mut input, &mut replay) {
                failure = Some(error);
                break;
            }
        }
        let mut answer = json!({
            "step": self.step,
            "steps": self.step - start,
            "same": replay.diverged_by.is_none() && failure.is_none(),
            "hash": format!("{:016x}", self.hash(project)?),
        });
        if let Some(fields) = answer.as_object_mut() {
            if let Some(step) = replay.diverged_by {
                fields.insert("diverged_between".into(), json!([replay.good_until, step]));
            }
            if let Some(error) = failure {
                fields.insert("error".into(), crate::session::describe(&error));
            }
        }
        Ok(answer)
    }

    fn replay_entry(&mut self, project: &mut P, input: &mut &[u8], replay: &mut Replay) -> Result<()> {
        match u8::decode(input)? {
            STEPS => {
                let count = u32::decode(input)?;
                let held = P::Input::decode(&mut take_bytes(input)?)?;
                for _ in 0..count {
                    if replay.limit == 0 {
                        break;
                    }
                    replay.limit -= 1;
                    self.advance(project, &held)?;
                }
            }
            EDIT => {
                let request = serde_json::from_slice(take_bytes(input)?)
                    .map_err(|error| bad(format_args!("recorded change: {error}")))?;
                let _ = self.apply_change(project, &Arguments(&request));
            }
            HASH => {
                let expected = u64::decode(input)?;
                if expected == self.hash(project)? {
                    replay.good_until = self.step;
                } else {
                    replay.diverged_by = Some(self.step);
                }
            }
            _ => return Err(damaged()),
        }
        Ok(())
    }
}
