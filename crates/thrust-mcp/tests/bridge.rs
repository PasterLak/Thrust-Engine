#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Bridge {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: u64,
}

fn arena() -> PathBuf {
    let folder = Path::new(env!("CARGO_BIN_EXE_thrust-mcp")).parent().unwrap();
    folder
        .join("examples/arena")
        .with_extension(std::env::consts::EXE_EXTENSION)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("thrust-mcp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

impl Bridge {
    fn new() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_thrust-mcp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            id: 0,
        }
    }

    fn send(&mut self, method: &str, parameters: Value) -> Value {
        self.id += 1;
        let request = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": parameters});
        writeln!(self.input.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], self.id);
        answer
    }

    fn raw(&mut self, name: &str, arguments: Value) -> Value {
        self.send("tools/call", json!({"name": name, "arguments": arguments}))["result"].take()
    }

    fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.raw(name, arguments);
        assert!(result.get("isError").is_none(), "{result}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }

    fn error(&mut self, name: &str, arguments: Value) -> String {
        let result = self.raw(name, arguments);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().into()
    }

    fn finish(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn an_agent_plays_the_arena_through_the_bridge() {
    let folder = folder("play");
    let mut bridge = Bridge::new();
    let hello = bridge.send("initialize", json!({"protocolVersion": "2025-03-26"}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-03-26");
    writeln!(
        bridge.input.as_mut().unwrap(),
        "{}",
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
    .unwrap();
    let tools = bridge.send("tools/list", json!({}));
    let tools = &tools["result"]["tools"];
    assert_eq!(tools.as_array().unwrap().len(), 7);
    assert!(tools.to_string().len() < 8192);
    assert!(bridge.error("query", json!({})).contains("project start"));

    let start = json!({"action": "start", "command": [arena()], "folder": folder});
    assert_eq!(bridge.ok("project", start.clone())["project"], "arena");
    assert!(bridge.error("project", start).contains("already"));
    assert!(
        bridge.ok("info", json!({}))["input"]
            .as_str()
            .unwrap()
            .contains("strike")
    );
    bridge.ok("state", json!({"action": "record", "name": "win"}));
    let fight = json!({"action": "step", "input": {"strike": true}, "until": "count(Enemy) = 0"});
    assert_eq!(bridge.ok("time", fight)["stopped"], "until");
    bridge.ok("time", json!({"action": "step"}));
    assert_eq!(
        bridge.ok("query", json!({"resource": "Score.kills"}))["Score.kills"],
        5
    );
    assert_eq!(
        bridge.ok("query", json!({"entity": "Door"}))["Door"]["open"],
        true
    );
    let hash = bridge.ok("state", json!({"action": "stop"}))["hash"].clone();
    let picture = bridge.raw("see", json!({"what": "picture", "inline": true}));
    assert!(
        picture["content"][1]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );
    assert!(
        bridge
            .error("query", json!({"with": ["Dragon"]}))
            .contains("Enemy")
    );
    let log = bridge.ok("project", json!({"action": "log"}));
    assert!(log["log"].as_str().unwrap().contains("arena waits"));
    assert_eq!(
        bridge.ok("project", json!({"action": "stop"}))["project"],
        "ended"
    );

    bridge.ok(
        "project",
        json!({"action": "start", "command": [arena()], "folder": folder}),
    );
    let replay = bridge.ok("state", json!({"action": "replay", "name": "win"}));
    assert_eq!((&replay["same"], &replay["hash"]), (&json!(true), &hash));
    bridge.finish();
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_program_that_fails_is_reported_with_its_output() {
    let mut bridge = Bridge::new();
    let text = bridge.error(
        "project",
        json!({"action": "start", "command": [env!("CARGO_BIN_EXE_thrust-mcp"), "x"], "seconds": 20}),
    );
    assert!(text.contains("ended with"));
    let missing = json!({"action": "start", "command": ["no-such-program-here"]});
    assert!(bridge.error("project", missing).contains("mcp.project"));
    assert_eq!(bridge.send("nonsense", json!({}))["error"]["code"], -32601);
    bridge.finish();
}

#[test]
fn a_running_project_is_attached_and_left_running() {
    let folder = folder("attach");
    let endpoint = folder.join("arena.json");
    let mut project = Command::new(arena())
        .env("THRUST_AGENT", &endpoint)
        .current_dir(&folder)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    while !endpoint.is_file() {
        assert!(project.try_wait().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut bridge = Bridge::new();
    let status = bridge.ok("project", json!({"action": "attach", "endpoint": endpoint}));
    assert_eq!(status["process"], project.id());
    bridge.ok("time", json!({"action": "step", "count": 4}));
    bridge.ok("project", json!({"action": "stop"}));
    assert!(project.try_wait().unwrap().is_none());
    let status = bridge.ok("project", json!({"action": "attach", "endpoint": endpoint}));
    assert_eq!(status["step"], 4);
    project.kill().unwrap();
    project.wait().unwrap();
    assert!(bridge.error("query", json!({})).contains("agent.connection"));
    bridge.finish();
    std::fs::remove_dir_all(folder).unwrap();
}
