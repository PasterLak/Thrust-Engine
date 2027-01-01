use crate::base64;
use crate::launch::Workbench;
use serde_json::{Value, json};
use thrust_core::{Error, Result};

const LARGEST_INLINE_PICTURE: usize = 4 << 20;

pub const INSTRUCTIONS: &str = "Observe and control a running ThrustEngine project. Call project start or attach first, \
then info for the names of components, resources and inputs. Entities are written as 12v0 or as a component only one \
entity has, like Player. Prefer query and see view to pictures. Save a state before experiments.";

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn texts(description: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": description })
}

fn number(description: &str) -> Value {
    json!({ "type": "number", "description": description })
}

fn whole(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn flag(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

fn object(description: &str) -> Value {
    json!({ "type": "object", "description": description })
}

fn one_of(choices: &[&str]) -> Value {
    json!({ "type": "string", "enum": choices })
}

fn tool(name: &str, description: &str, properties: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties },
    })
}

pub fn definitions() -> Vec<Value> {
    let limit = || whole("Most rows");
    let bytes = || whole("Largest answer, 1700 by default");
    vec![
        tool(
            "project",
            "Start a project built with thrust-agent, attach to one that already runs, stop it, or read its console output.",
            json!({
                "action": one_of(&["start", "attach", "status", "log", "stop"]),
                "command": texts("start: program and arguments, like [\"cargo\", \"run\"]"),
                "folder": text("start: working folder"),
                "env": object("start: extra environment variables"),
                "seconds": number("start, status: longest wait until it answers, 60 by default"),
                "name": text("attach: project name, when several run"),
                "endpoint": text("attach: endpoint file, when it is not in the usual folder"),
                "lines": whole("log: number of last lines, 20 by default"),
            }),
        ),
        tool(
            "info",
            "catalogue: components, resources, systems and the input type. stats: step time, measures. memory: bytes, peak and growth since the last question for each owner, the most grown first. events: what the project logged. broken: numbers that are NaN or infinite.",
            json!({
                "what": one_of(&["catalogue", "stats", "memory", "events", "broken"]),
                "find": text("catalogue: part of a name"),
                "since": whole("events: cursor of the last answer"),
                "limit": limit(),
                "bytes": bytes(),
            }),
        ),
        tool(
            "query",
            "Read one entity, one resource, or search entities. Rows show the components in show, or those in with.",
            json!({
                "entity": text("12v0, or a component only one entity has"),
                "resource": text("Name, or a path like Score.points"),
                "with": texts("Components an entity must have"),
                "without": texts("Components it must not have"),
                "where": texts("Conditions like \"Health.points < 20\""),
                "near": object("{to: entity or [x, y, z], radius}, sorts by distance"),
                "show": texts("Components or paths like Position.x"),
                "limit": limit(),
                "offset": whole("Rows to skip"),
                "bytes": bytes(),
            }),
        ),
        tool(
            "change",
            "Spawn an entity, change or despawn one, or change resources. Objects may hold only the fields to change, a new component needs all.",
            json!({
                "spawn": object("{Component: value}"),
                "resource": object("{Resource: value}"),
                "entity": text("Entity to change"),
                "set": object("{Component: value}, adds or changes"),
                "remove": texts("Components to remove"),
                "parent": text("New parent entity, or none"),
                "despawn": flag("Remove the entity and its children"),
            }),
        ),
        tool(
            "time",
            "step runs fixed steps at full speed and then pauses. until stops it as soon as all conditions hold.",
            json!({
                "action": one_of(&["status", "step", "pause", "resume", "input"]),
                "count": whole("step: number of steps, 1 by default, at most 3600 with until"),
                "until": texts("step: like \"distance(Player, Door) < 1.5\", \"count(Enemy) = 0\", \"Player.Health.points < 5\", \"Score.points > 3\""),
                "input": object("Fields of the input type held during these steps, or while running"),
                "seconds": number("step: longest real time, 20 by default, 50 at most"),
                "speed": number("resume: 1 is real time"),
            }),
        ),
        tool(
            "see",
            "view lists what the camera sees as text: screen rectangle from 0 to 1, distance and coverage, ignoring occlusion. picture saves a PNG.",
            json!({
                "what": one_of(&["view", "picture"]),
                "with": texts("view: only entities with these components"),
                "limit": limit(),
                "name": text("picture: file name"),
                "region": json!({ "type": "array", "items": { "type": "number" }, "description": "picture: left, top, right, bottom from 0 to 1" }),
                "width": whole("picture: largest width"),
                "compare": text("picture: PNG file to compare with"),
                "tolerance": number("picture: largest mean difference, 0.01 by default"),
                "inline": flag("picture: return the image too, costs many tokens"),
            }),
        ),
        tool(
            "state",
            "Save, load, compare and hash the whole world. record, stop and replay keep a run with its inputs and changes, and replay checks it against stored hashes.",
            json!({
                "action": one_of(&["hash", "save", "load", "drop", "list", "diff", "record", "stop", "replay"]),
                "name": text("Name of the state or recording"),
                "file": flag("save: also write a file that later runs can load"),
                "other": text("diff: second state, the current one by default"),
                "count": whole("replay: stop after this many steps to look around"),
                "limit": limit(),
                "bytes": bytes(),
            }),
        ),
    ]
}

fn picture_content(answer: &Value) -> Result<Value> {
    let file = answer.get("file").and_then(Value::as_str).unwrap_or("");
    let bytes = std::fs::read(file).map_err(Error::wrap("mcp.picture", file))?;
    if bytes.len() > LARGEST_INLINE_PICTURE {
        return Err(Error::new(
            "mcp.picture",
            "the picture is too large to return, give a width or a region",
        ));
    }
    Ok(json!({ "type": "image", "mimeType": "image/png", "data": base64::encode(&bytes) }))
}

fn run(workbench: &mut Workbench, name: &str, arguments: &Value) -> Result<Vec<Value>> {
    let known = ["info", "query", "change", "time", "see", "state"];
    let answer = if name == "project" {
        workbench.project(arguments)?
    } else if known.contains(&name) {
        let mut request = arguments.as_object().cloned().unwrap_or_default();
        request.insert("do".into(), name.into());
        workbench.request(&request.into())?
    } else {
        return Err(Error::new("mcp.unknown_tool", format_args!("no tool {name}")));
    };
    let mut content = vec![json!({ "type": "text", "text": answer.to_string() })];
    if name == "see" && arguments.get("inline").and_then(Value::as_bool) == Some(true) {
        content.push(picture_content(&answer)?);
    }
    Ok(content)
}

pub fn call(workbench: &mut Workbench, parameters: &Value) -> Value {
    let name = parameters.get("name").and_then(Value::as_str).unwrap_or("");
    let arguments = parameters.get("arguments").unwrap_or(&Value::Null);
    match run(workbench, name, arguments) {
        Ok(content) => json!({ "content": content }),
        Err(error) => json!({
            "content": [{ "type": "text", "text": error.to_string() }],
            "isError": true,
        }),
    }
}
