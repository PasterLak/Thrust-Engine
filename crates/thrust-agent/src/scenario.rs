use crate::arguments::Arguments;
use crate::condition::Condition;
use crate::project::{Project, Setup};
use crate::session::{Session, describe};
use serde_json::{Value, json};
use std::fmt;
use std::path::Path;
use thrust_core::{Error, Result, caught};
use thrust_ecs::World;

pub struct Scenario<P: Project> {
    name: String,
    pub(crate) project: P,
    pub(crate) session: Session<P>,
}

pub struct Report {
    pub scenario: String,
    pub step: u64,
    pub error: Error,
    pub evidence: Vec<Evidence>,
}

pub struct Evidence {
    pub kind: &'static str,
    pub file: Result<String>,
}

fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    caught("scenario.panicked", work)?
}

impl<P: Project> Scenario<P> {
    pub fn run(
        name: &str,
        setup: Setup,
        project: P,
        play: impl FnOnce(&mut Self) -> Result<()>,
    ) -> std::result::Result<(), Report> {
        let mut scenario = Self {
            name: format!("scenario-{name}"),
            project,
            session: Session::new(setup),
        };
        let played = guarded(|| {
            let request = json!({ "name": scenario.name });
            scenario
                .session
                .record(&mut scenario.project, &Arguments(&request))?;
            play(&mut scenario)
        });
        played.map_err(|error| scenario.report(error))
    }

    pub fn step(&self) -> u64 {
        self.session.step
    }

    pub fn world(&mut self) -> &World {
        self.project.world()
    }

    pub fn ask(&mut self, request: &Value) -> Result<Value> {
        let arguments = Arguments(request);
        if arguments.text("do")? == Some("state")
            && matches!(arguments.text("action")?, Some("record" | "stop"))
        {
            return Err(Error::new("scenario.recorded", "a scenario is recorded already"));
        }
        self.session.dispatch(&mut self.project, request)
    }

    pub fn hold(&mut self, input: &P::Input, steps: u64) -> Result<()> {
        (0..steps).try_for_each(|_| self.session.advance(&mut self.project, input))
    }

    pub fn until(&mut self, input: &P::Input, conditions: &[&str], most: u64) -> Result<u64> {
        let conditions = Condition::parse_all(conditions)?;
        for ran in 0..=most {
            let missing = self.missing(&conditions)?;
            if missing.is_empty() {
                return Ok(ran);
            }
            if ran == most {
                return Err(Error::new(
                    "scenario.not_reached",
                    format_args!("after {most} steps {missing}"),
                ));
            }
            self.session.advance(&mut self.project, input)?;
        }
        Ok(most)
    }

    pub fn expect(&mut self, conditions: &[&str]) -> Result<()> {
        let missing = self.missing(&Condition::parse_all(conditions)?)?;
        if missing.is_empty() {
            return Ok(());
        }
        Err(Error::new("scenario.unexpected", missing))
    }

    pub(crate) fn missing(&mut self, conditions: &[Condition]) -> Result<String> {
        let scene = self.session.scene(&mut self.project);
        let mut missing = String::new();
        for condition in conditions {
            if let Some(found) = condition.broken_by(&scene)? {
                let comma = if missing.is_empty() { "" } else { ", " };
                missing += &format!("{comma}expected {}, found {found}", condition.text);
            }
        }
        Ok(missing)
    }

    pub fn looks_like(&mut self, kept: &Path, tolerance: f64) -> Result<()> {
        let stem = kept.file_stem().unwrap_or_default().to_string_lossy();
        let mut request = json!({ "name": format!("{}-{stem}", self.name), "tolerance": tolerance });
        let known = kept.exists();
        if known {
            request["compare"] = kept.to_string_lossy().into();
        }
        let answer = self.session.picture(&mut self.project, &Arguments(&request))?;
        let file = answer["file"].as_str().unwrap_or_default();
        if !known {
            return Err(Error::new(
                "scenario.no_kept_picture",
                format_args!("look at {file} and keep it as {}", kept.display()),
            ));
        }
        if answer["same"] == true {
            return Ok(());
        }
        Err(Error::new(
            "scenario.looks_different",
            format_args!(
                "{file} differs from {} by {} on average, in {} of the pixels",
                kept.display(),
                answer["mean_difference"],
                answer["changed_pixels"]
            ),
        ))
    }

    fn report(mut self, error: Error) -> Report {
        let step = self.session.step;
        let mut evidence = Vec::new();
        for kind in ["recording", "state", "picture"] {
            let file = guarded(|| self.keep(kind));
            if !matches!(&file, Err(error) if error.code == "agent.no_picture") {
                evidence.push(Evidence { kind, file });
            }
        }
        Report {
            scenario: self.name,
            step,
            error,
            evidence,
        }
    }

    fn keep(&mut self, kind: &str) -> Result<String> {
        let (session, project) = (&mut self.session, &mut self.project);
        let request = json!({ "name": self.name, "file": true });
        let arguments = Arguments(&request);
        let answer = match kind {
            "recording" => session.stop_recording(project)?,
            "state" => session.save(project, &arguments)?,
            _ => session.picture(project, &arguments)?,
        };
        let file = Path::new(answer["file"].as_str().unwrap_or_default());
        let whole = std::path::absolute(file).map_err(Error::wrap("scenario.evidence", file.display()))?;
        Ok(whole.display().to_string())
    }
}

impl Report {
    pub fn file(&self, kind: &str) -> Option<&str> {
        let found = self.evidence.iter().find(|evidence| evidence.kind == kind)?;
        found.file.as_deref().ok()
    }

    pub fn to_json(&self) -> Value {
        let mut report = json!({
            "scenario": self.scenario,
            "step": self.step,
            "error": describe(&self.error),
        });
        for evidence in &self.evidence {
            report[evidence.kind] = match &evidence.file {
                Ok(file) => file.as_str().into(),
                Err(error) => describe(error),
            };
        }
        report
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} failed at step {}: {}",
            self.scenario, self.step, self.error
        )?;
        for Evidence { kind, file } in &self.evidence {
            match file {
                Ok(file) => write!(f, "\n  {kind} {file}")?,
                Err(error) => write!(f, "\n  no {kind}: {error}")?,
            }
        }
        Ok(())
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Report {}
