use crate::arguments::{Arguments, bad};
use crate::condition::Condition;
use crate::project::Project;
use crate::session::{Session, describe};
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};
use thrust_core::{EventLog, Result};
use thrust_reflect::Reflect;

const SAMPLES: usize = 256;
const UNTIL_STEPS: u64 = 3600;
const DEFAULT_SECONDS: f64 = 20.0;
const LONGEST_SECONDS: f64 = 50.0;
const STEPS_PER_FRAME: u32 = 8;

pub(crate) struct Timings {
    samples: [f32; SAMPLES],
    count: usize,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            samples: [0.0; SAMPLES],
            count: 0,
        }
    }
}

impl Timings {
    fn push(&mut self, milliseconds: f32) {
        self.samples[self.count % SAMPLES] = milliseconds;
        self.count += 1;
    }

    pub fn show(&self) -> Value {
        let mut sorted = self.samples;
        let sorted = &mut sorted[..self.count.min(SAMPLES)];
        sorted.sort_unstable_by(f32::total_cmp);
        let Some(last) = sorted.len().checked_sub(1) else {
            return Value::Null;
        };
        let at = |share: f32| sorted[(last as f32 * share).round() as usize].show();
        json!({ "median": at(0.5), "p99": at(0.99), "max": at(1.0), "samples": sorted.len() })
    }
}

fn input_from<I: Reflect + Default>(value: Option<&Value>) -> Result<Option<I>> {
    value
        .map(|value| {
            let mut input = I::default();
            input.patch(value).map(|()| input)
        })
        .transpose()
}

impl<P: Project> Session<P> {
    pub(crate) fn advance(&mut self, project: &mut P, input: &P::Input) -> Result<()> {
        if let Some(mut log) = project.world().resource_mut::<EventLog>() {
            log.set_step(self.step);
        }
        self.record_input(input);
        let begun = Instant::now();
        let outcome = project.step(input);
        self.timings.push(begun.elapsed().as_secs_f32() * 1000.0);
        self.step += 1;
        self.record_hash(project)?;
        if let Err(error) = outcome {
            self.running = false;
            if let Some(mut log) = project.world().resource_mut::<EventLog>() {
                log.push(error.code, error.message.clone());
            }
            self.failure = Some(error.clone());
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn live(&mut self, project: &mut P, input: &P::Input, elapsed: f32) {
        if !self.running {
            self.debt = 0.0;
            return;
        }
        let step = self.setup.step_seconds;
        self.debt = (self.debt + elapsed * self.speed).min(step * STEPS_PER_FRAME as f32);
        while self.running && self.debt >= step {
            self.debt -= step;
            let held = self.held.take();
            let _ = self.advance(project, held.as_ref().unwrap_or(input));
            self.held = held;
        }
    }

    fn status(&self) -> Map<String, Value> {
        let mut status = Map::new();
        status.insert("step".into(), self.step.into());
        status.insert("running".into(), self.running.into());
        if let Some(error) = &self.failure {
            status.insert("failure".into(), describe(error));
        }
        status
    }

    pub(crate) fn time(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        match arguments.text("action")?.unwrap_or("status") {
            "status" => {}
            "pause" => self.running = false,
            "resume" => {
                let speed = arguments.number("speed")?.unwrap_or(1.0);
                if !(speed > 0.0 && speed <= 100.0) {
                    return Err(bad("speed must be above 0 and at most 100"));
                }
                self.speed = speed as f32;
                self.held = input_from(arguments.get("input"))?;
                self.failure = None;
                self.running = true;
            }
            "input" => self.held = input_from(arguments.get("input"))?,
            "step" => return self.step_many(project, arguments),
            other => {
                return Err(bad(format_args!(
                    "unknown action {other}, only step, pause, resume, input and status"
                )));
            }
        }
        Ok(self.status().into())
    }

    fn step_many(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let until = Condition::parse_all(&arguments.texts("until")?)?;
        let input = input_from(arguments.get("input"))?;
        let most = if until.is_empty() { 1 } else { UNTIL_STEPS };
        let count = arguments.count("count")?.unwrap_or(most);
        let seconds = arguments.number("seconds")?.unwrap_or(DEFAULT_SECONDS);
        let budget = Duration::from_secs_f64(seconds.clamp(0.0, LONGEST_SECONDS));
        self.running = false;
        self.failure = None;
        let held = self.held.take();
        let idle = P::Input::default();
        let input = input.as_ref().or(held.as_ref()).unwrap_or(&idle);

        let begun = Instant::now();
        let events = project.world().resource::<EventLog>().map(EventLog::cursor);
        let mut ran = 0;
        let mut trouble = None;
        let stopped = loop {
            let scene = self.scene(project);
            let mut reached = !until.is_empty();
            for condition in &until {
                match condition.holds(&scene) {
                    Ok(holds) => reached = reached && holds,
                    Err(error) => {
                        reached = false;
                        trouble = Some(error);
                    }
                }
            }
            if let Some(error) = &trouble {
                if ran == 0 {
                    self.held = held;
                    return Err(error.clone());
                }
                break "condition failed";
            }
            if reached {
                break "until";
            }
            if ran >= count {
                break "count";
            }
            if begun.elapsed() > budget {
                break "time";
            }
            ran += 1;
            if let Err(error) = self.advance(project, input) {
                trouble = Some(error);
                break "step failed";
            }
        };
        self.held = held;
        let mut answer = Map::new();
        answer.insert("step".into(), self.step.into());
        answer.insert("ran".into(), ran.into());
        answer.insert("stopped".into(), stopped.into());
        if let Some(error) = &trouble {
            answer.insert("error".into(), describe(error));
        }
        let log = project.world().resource::<EventLog>();
        if let (Some(log), Some(cursor)) = (log, events)
            && log.cursor() > cursor
        {
            answer.insert("events_since".into(), cursor.into());
        }
        Ok(answer.into())
    }
}
