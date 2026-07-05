mod boost;
mod state;
mod tools;

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn main() {
    eprintln!(
        "[fable5-mcp] v{} starting (data dir: {})",
        env!("CARGO_PKG_VERSION"),
        state::data_dir().display()
    );

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[fable5-mcp] parse error: {e}");
                continue;
            }
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        // Notifications (no id) require no response.
        let Some(id) = msg.get("id").cloned() else {
            continue;
        };
        let response = match method {
            "initialize" => handle_initialize(&msg, id),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({
                "jsonrpc": "2.0", "id": id,
                "result": {"tools": tools::tool_definitions()}
            }),
            "tools/call" => handle_tool_call(&msg, id),
            "prompts/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"prompts": []}}),
            "resources/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"resources": []}}),
            "resources/templates/list" => {
                json!({"jsonrpc": "2.0", "id": id, "result": {"resourceTemplates": []}})
            }
            _ => json!({
                "jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": format!("method not found: {method}")}
            }),
        };
        if writeln!(out, "{response}").is_err() {
            break;
        }
        let _ = out.flush();
    }
    eprintln!("[fable5-mcp] stdin closed, shutting down");
}

fn handle_initialize(msg: &Value, id: Value) -> Value {
    let requested = msg
        .get("params")
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str)
        .unwrap_or("2025-06-18");
    json!({
        "jsonrpc": "2.0", "id": id,
        "result": {
            "protocolVersion": requested,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "fable5-mcp", "version": env!("CARGO_PKG_VERSION")},
            "instructions": boost::server_instructions()
        }
    })
}

fn handle_tool_call(msg: &Value, id: Value) -> Value {
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    match tools::call_tool(name, &args) {
        Ok(text) => json!({
            "jsonrpc": "2.0", "id": id,
            "result": {"content": [{"type": "text", "text": text}], "isError": false}
        }),
        Err(text) => json!({
            "jsonrpc": "2.0", "id": id,
            "result": {"content": [{"type": "text", "text": text}], "isError": true}
        }),
    }
}
