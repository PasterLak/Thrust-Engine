use serde_json::{Value, json};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use thrust_agent::{Client, ENDPOINT_VARIABLE, endpoint_folder};
use thrust_core::{Error, Result};

const START_SECONDS: f64 = 60.0;
const LONGEST_START_SECONDS: f64 = 600.0;
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const EXIT_TIME: Duration = Duration::from_secs(5);
const LOG_LINES: u64 = 20;
const LOG_BYTES: u64 = 1700;

struct Launched {
    child: Child,
    endpoint: PathBuf,
    log: PathBuf,
}

#[derive(Default)]
pub struct Workbench {
    client: Option<Client>,
    launched: Option<Launched>,
    launches: u32,
    logs: Vec<PathBuf>,
}

fn text<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments.get(name).and_then(Value::as_str)
}

fn failed(message: impl std::fmt::Display) -> Error {
    Error::new("mcp.project", message)
}

fn tail(path: &Path, lines: u64) -> Result<String> {
    let read = || {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(LOG_BYTES)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        std::io::Result::Ok(bytes)
    };
    let bytes = read().map_err(Error::wrap("mcp.log", path.display()))?;
    let content = String::from_utf8_lossy(&bytes);
    let all: Vec<_> = content.lines().collect();
    Ok(all[all.len().saturating_sub(lines as usize)..].join("\n"))
}

impl Launched {
    fn exit_report(&mut self) -> Option<Error> {
        let status = self.child.try_wait().ok().flatten()?;
        let log = tail(&self.log, LOG_LINES).unwrap_or_default();
        Some(failed(format_args!("the project ended with {status}\n{log}")))
    }

    fn finish(&mut self, patience: Duration) -> &'static str {
        let begun = Instant::now();
        while begun.elapsed() < patience {
            if let Ok(Some(_)) = self.child.try_wait() {
                return "ended";
            }
            thread::sleep(POLL_INTERVAL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        "killed"
    }
}

impl Workbench {
    pub fn project(&mut self, arguments: &Value) -> Result<Value> {
        let seconds = arguments.get("seconds").and_then(Value::as_f64);
        let seconds = seconds.unwrap_or(START_SECONDS).clamp(0.0, LONGEST_START_SECONDS);
        match text(arguments, "action").unwrap_or("status") {
            "start" => {
                self.start(arguments)?;
                self.wait(Duration::from_secs_f64(seconds))
            }
            "attach" => self.attach(arguments),
            "status" => self.wait(Duration::from_secs_f64(seconds)),
            "log" => {
                let lines = arguments.get("lines").and_then(Value::as_u64);
                let launched = self.launched.as_ref();
                let log = &launched
                    .ok_or_else(|| failed("only a started project has a log here"))?
                    .log;
                Ok(
                    json!({ "file": log.display().to_string(), "log": tail(log, lines.unwrap_or(LOG_LINES))? }),
                )
            }
            "stop" => Ok(self.stop()),
            other => Err(failed(format_args!("unknown action {other}"))),
        }
    }

    fn start(&mut self, arguments: &Value) -> Result<()> {
        if self.client.is_some() || self.launched.is_some() {
            return Err(failed("a project is already in use, stop it first"));
        }
        let command: Vec<&str> = arguments
            .get("command")
            .and_then(Value::as_array)
            .map(|parts| parts.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let Some((program, rest)) = command.split_first() else {
            return Err(failed("start needs a command, like [\"cargo\", \"run\"]"));
        };
        self.launches += 1;
        let folder = endpoint_folder();
        std::fs::create_dir_all(&folder).map_err(Error::wrap("mcp.project", folder.display()))?;
        let name = format!("mcp-{}-{}", std::process::id(), self.launches);
        let endpoint = folder.join(&name).with_extension("json");
        let log = folder.join(&name).with_extension("log");
        let _ = std::fs::remove_file(&endpoint);
        let output = File::create(&log).map_err(Error::wrap("mcp.project", log.display()))?;
        self.logs.push(log.clone());
        let errors = output
            .try_clone()
            .map_err(Error::wrap("mcp.project", log.display()))?;
        let mut process = Command::new(program);
        process
            .args(rest)
            .env(ENDPOINT_VARIABLE, &endpoint)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(errors);
        if let Some(folder) = text(arguments, "folder") {
            process.current_dir(folder);
        }
        if let Some(variables) = arguments.get("env").and_then(Value::as_object) {
            for (name, value) in variables {
                let value = value.as_str().map_or_else(|| value.to_string(), String::from);
                process.env(name, value);
            }
        }
        let child = process.spawn().map_err(Error::wrap("mcp.project", program))?;
        self.launched = Some(Launched { child, endpoint, log });
        Ok(())
    }

    fn wait(&mut self, patience: Duration) -> Result<Value> {
        let begun = Instant::now();
        loop {
            if let Some(report) = self.launched.as_mut().and_then(Launched::exit_report) {
                self.launched = None;
                self.client = None;
                return Err(report);
            }
            if self.client.is_some() {
                return self.status();
            }
            let Some(launched) = &self.launched else {
                return Ok(json!({ "project": null, "hint": "start or attach first" }));
            };
            if launched.endpoint.is_file() {
                self.client = Some(Client::connect(&launched.endpoint)?);
                continue;
            }
            if begun.elapsed() >= patience {
                return Ok(json!({
                    "project": "still starting, ask for the status again",
                    "log": tail(&launched.log, 5)?,
                }));
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn status(&mut self) -> Result<Value> {
        let mut status = self.request(&json!({ "do": "time", "action": "status" }))?;
        if let (Some(client), Some(fields)) = (&self.client, status.as_object_mut()) {
            fields.insert("project".into(), client.endpoint.project.as_str().into());
            fields.insert("process".into(), client.endpoint.process.into());
        }
        Ok(status)
    }

    fn attach(&mut self, arguments: &Value) -> Result<Value> {
        if self.client.is_some() || self.launched.is_some() {
            return Err(failed("a project is already in use, stop it first"));
        }
        if let Some(endpoint) = text(arguments, "endpoint") {
            self.client = Some(Client::connect(Path::new(endpoint))?);
            return self.status();
        }
        let wanted = text(arguments, "name");
        let mut found = Vec::new();
        for entry in std::fs::read_dir(endpoint_folder())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            if let Ok(client) = Client::connect(&path)
                && wanted.is_none_or(|name| client.endpoint.project == name)
            {
                found.push(client);
            }
        }
        match (found.pop(), found.is_empty()) {
            (Some(client), true) => {
                self.client = Some(client);
                self.status()
            }
            (Some(client), false) => {
                found.push(client);
                let names: Vec<_> = found
                    .iter()
                    .map(|client| format!("{} ({})", client.endpoint.project, client.endpoint.process))
                    .collect();
                Err(failed(format_args!(
                    "several projects run, give a name or an endpoint: {}",
                    names.join(", ")
                )))
            }
            (None, _) => Err(failed(format_args!(
                "no running project answers in {}, it must be built with thrust-agent and serve no other client",
                endpoint_folder().display()
            ))),
        }
    }

    fn stop(&mut self) -> Value {
        let client = self.client.take();
        let Some(mut launched) = self.launched.take() else {
            return json!({ "project": if client.is_some() { "released, it keeps running" } else { "none" } });
        };
        let asked = client.is_some_and(|mut client| client.request(&json!({ "do": "quit" })).is_ok());
        let outcome = launched.finish(if asked { EXIT_TIME } else { Duration::ZERO });
        let _ = std::fs::remove_file(&launched.endpoint);
        json!({ "project": outcome, "log": launched.log.display().to_string() })
    }

    pub fn request(&mut self, request: &Value) -> Result<Value> {
        let client = self
            .client
            .as_mut()
            .ok_or_else(|| failed("no project is connected, use project start or attach"))?;
        let mut answer = match client.request(request) {
            Ok(answer) => answer,
            Err(error) => {
                self.client = None;
                thread::sleep(POLL_INTERVAL);
                let report = self.launched.as_mut().and_then(Launched::exit_report);
                if report.is_some() {
                    self.launched = None;
                }
                return Err(report.unwrap_or(error));
            }
        };
        if let Some(value) = answer.get_mut("ok") {
            return Ok(value.take());
        }
        let part = |name: &str| {
            let part = answer.pointer(&format!("/error/{name}")).and_then(Value::as_str);
            part.unwrap_or("unknown").to_string()
        };
        Err(Error::new(
            "mcp.refused",
            format_args!("{}: {}", part("code"), part("message")),
        ))
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        self.stop();
        for log in &self.logs {
            let _ = std::fs::remove_file(log);
        }
    }
}
