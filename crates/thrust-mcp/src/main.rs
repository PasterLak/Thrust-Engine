mod base64;
mod launch;
mod tools;

use launch::Workbench;
use serde_json::{Value, json};
use std::io::{BufRead, Write};

const PROTOCOL: &str = "2025-06-18";
const METHOD_NOT_FOUND: i32 = -32601;
const PARSE_ERROR: i32 = -32700;

fn result_for(workbench: &mut Workbench, method: &str, parameters: &Value) -> Option<Value> {
    Some(match method {
        "initialize" => {
            let version = parameters.get("protocolVersion").and_then(Value::as_str);
            json!({
                "protocolVersion": version.unwrap_or(PROTOCOL),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "thrust-mcp", "version": env!("CARGO_PKG_VERSION") },
                "instructions": tools::INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::definitions() }),
        "tools/call" => tools::call(workbench, parameters),
        _ => return None,
    })
}

fn respond(workbench: &mut Workbench, line: &str) -> Option<Value> {
    let request: Value = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => {
            let error = json!({ "code": PARSE_ERROR, "message": error.to_string() });
            return Some(json!({ "jsonrpc": "2.0", "id": null, "error": error }));
        }
    };
    let id = request.get("id")?;
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let parameters = request.get("params").unwrap_or(&Value::Null);
    Some(match result_for(workbench, method, parameters) {
        Some(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        None => {
            let error = json!({ "code": METHOD_NOT_FOUND, "message": format!("no method {method}") });
            json!({ "jsonrpc": "2.0", "id": id, "error": error })
        }
    })
}

fn main() -> std::io::Result<()> {
    let mut workbench = Workbench::default();
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = respond(&mut workbench, &line) {
            writeln!(output, "{answer}")?;
            output.flush()?;
        }
    }
    Ok(())
}
