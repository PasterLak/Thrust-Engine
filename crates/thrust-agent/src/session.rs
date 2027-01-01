use crate::arguments::{Arguments, bad};
use crate::project::{Project, Setup};
use crate::recording::Recorder;
use crate::scene::Scene;
use crate::state::Saved;
use crate::time::Timings;
use serde_json::{Value, json};
use thrust_core::{Error, MemoryReport, Result};
use thrust_reflect::Registry;

pub struct Session<P: Project> {
    pub(crate) setup: Setup,
    pub(crate) step: u64,
    pub(crate) running: bool,
    pub(crate) speed: f32,
    pub(crate) debt: f32,
    pub(crate) held: Option<P::Input>,
    pub(crate) failure: Option<Error>,
    pub(crate) timings: Timings,
    pub(crate) saved: Vec<Saved>,
    pub(crate) recorder: Option<Recorder>,
    pub(crate) quit: bool,
    pub(crate) memory: MemoryReport,
}

pub(crate) fn describe(error: &Error) -> Value {
    json!({ "code": error.code, "message": error.message })
}

impl<P: Project> Session<P> {
    pub fn new(setup: Setup) -> Self {
        Self {
            running: setup.running,
            setup,
            step: 0,
            speed: 1.0,
            debt: 0.0,
            held: None,
            failure: None,
            timings: Timings::default(),
            saved: Vec::new(),
            recorder: None,
            quit: false,
            memory: MemoryReport::default(),
        }
    }

    pub(crate) fn scene<'a>(&'a self, project: &'a mut P) -> Scene<'a> {
        Scene {
            setup: &self.setup,
            world: project.world(),
        }
    }

    pub fn answer(&mut self, project: &mut P, request: &Value) -> Value {
        let mut answer = match self.dispatch(project, request) {
            Ok(value) => json!({ "ok": value }),
            Err(error) => json!({ "error": describe(&error) }),
        };
        if let (Some(id), Some(fields)) = (request.get("id"), answer.as_object_mut()) {
            fields.insert("id".into(), id.clone());
        }
        answer
    }

    pub(crate) fn dispatch(&mut self, project: &mut P, request: &Value) -> Result<Value> {
        let arguments = Arguments(request);
        match arguments.required("do")? {
            "info" => self.info(project, &arguments),
            "query" => self.query(project, &arguments),
            "change" => self.change(project, &arguments),
            "time" => self.time(project, &arguments),
            "see" => self.see(project, &arguments),
            "state" => self.state(project, &arguments),
            "quit" => {
                self.quit = true;
                Ok(json!({ "step": self.step }))
            }
            other => Err(bad(format_args!(
                "unknown command {other}, only info, query, change, time, see, state and quit"
            ))),
        }
    }

    pub fn replace_registry(&mut self, registry: Registry) {
        if !registry.same_shapes(&self.setup.registry) {
            self.saved.clear();
            self.recorder = None;
        }
        self.setup.registry = registry;
    }

    pub(crate) fn release(&mut self) {
        self.running = self.setup.running && self.failure.is_none();
        self.speed = 1.0;
        self.held = None;
    }
}
