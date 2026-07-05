//! Integration tests that drive the real fable5-mcp binary over stdio with
//! newline-delimited JSON-RPC 2.0, exactly as an MCP client would.
//!
//! Each test spawns its own server process with a unique FABLE5_HOME temp
//! dir passed via `Command::env` on the child (never `env::set_var` in the
//! test process), so tests stay parallel-safe. Temp dirs are removed on drop.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const BIN: &str = env!("CARGO_BIN_EXE_fable5-mcp");

/// Unique per-test data dir, removed on drop.
struct TempHome(PathBuf);

impl TempHome {
    fn new(tag: &str) -> TempHome {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "fable5-mcp-test-{}-{tag}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp home");
        TempHome(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The real server binary, spoken to over stdin/stdout.
struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Server {
    fn spawn(home: &Path) -> Server {
        let mut child = Command::new(BIN)
            .env("FABLE5_HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fable5-mcp");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = BufReader::new(child.stdout.take().expect("child stdout"));
        Server {
            child,
            stdin: Some(stdin),
            stdout,
            next_id: 0,
        }
    }

    /// Send one JSON-RPC request and read the matching response line.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{msg}").expect("write request");
        stdin.flush().expect("flush request");
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).expect("read response");
        assert!(n > 0, "server closed stdout while awaiting response to {method}");
        let resp: Value = serde_json::from_str(line.trim()).expect("parse response");
        assert_eq!(resp["id"], json!(id), "response id mismatch for {method}");
        resp
    }

    /// tools/call convenience: returns (text, isError).
    fn call_tool(&mut self, name: &str, args: Value) -> (String, bool) {
        let resp = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = &resp["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let is_error = result["isError"].as_bool().expect("isError flag");
        (text, is_error)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.stdin.take()); // EOF on stdin → server shuts down
        let _ = self.child.wait();
    }
}

#[test]
fn initialize_echoes_protocol_and_advertises_capabilities() {
    let home = TempHome::new("init");
    let mut srv = Server::spawn(home.path());
    let resp = srv.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "integration-test", "version": "0"}
        }),
    );
    let result = &resp["result"];
    assert_eq!(result["protocolVersion"], json!("2024-11-05"));
    assert!(
        result["capabilities"]["tools"].is_object(),
        "tools capability missing: {result}"
    );
    let instructions = result["instructions"].as_str().expect("instructions");
    assert!(instructions.contains("FABLE5 MODE"));
    assert_eq!(result["serverInfo"]["name"], json!("fable5-mcp"));
}

#[test]
fn tools_list_exposes_exactly_the_eleven_tools() {
    let home = TempHome::new("tools");
    let mut srv = Server::spawn(home.path());
    let resp = srv.request("tools/list", json!({}));
    let names: Vec<&str> = resp["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    let expected = [
        "boost",
        "work_start",
        "plan_set",
        "task_next",
        "task_done",
        "checkpoint_save",
        "resume",
        "standup",
        "work_complete",
        "memory_save",
        "memory_recall",
    ];
    assert_eq!(names, expected);
}

#[test]
fn prompts_list_is_empty_and_unknown_methods_error_cleanly() {
    let home = TempHome::new("prompts");
    let mut srv = Server::spawn(home.path());

    let resp = srv.request("prompts/list", json!({}));
    let prompts = resp["result"]["prompts"].as_array().expect("prompts array");
    assert!(prompts.is_empty(), "expected no prompts, got: {prompts:?}");

    // prompts/get is no longer served — must be a clean method-not-found error.
    let resp = srv.request("prompts/get", json!({"name": "anything"}));
    assert!(
        resp.get("error").is_some(),
        "expected a JSON-RPC error, got: {resp}"
    );
    assert_eq!(resp["error"]["code"], json!(-32601));

    // The server must survive the error and keep answering.
    let resp = srv.request("ping", json!({}));
    assert!(resp["result"].is_object());
}

#[test]
fn full_workflow_enforces_evidence_gates_end_to_end() {
    let home = TempHome::new("workflow");
    let mut srv = Server::spawn(home.path());

    let (text, err) = srv.call_tool(
        "work_start",
        json!({
            "goal": "Ship the regression test suite",
            "definition_of_done": ["cargo test passes", "workflow gates verified"]
        }),
    );
    assert!(!err, "work_start failed: {text}");
    assert!(text.contains("WORK SESSION S001 OPENED"));

    let (text, err) = srv.call_tool(
        "plan_set",
        json!({"tasks": [
            {"title": "Write the tests", "detail": "unit + integration"},
            {"title": "Run cargo test"}
        ]}),
    );
    assert!(!err, "plan_set failed: {text}");
    assert!(text.contains("PLAN REGISTERED"));

    let (text, err) = srv.call_tool("task_next", json!({}));
    assert!(!err, "task_next failed: {text}");
    assert!(text.contains("TASK #1"));

    // Thin evidence must be rejected without marking the task done.
    let (text, err) = srv.call_tool("task_done", json!({"task_id": 1, "evidence": "done"}));
    assert!(err, "thin evidence should be rejected");
    assert!(text.contains("EVIDENCE REJECTED"));

    let (text, err) = srv.call_tool(
        "task_done",
        json!({
            "task_id": 1,
            "evidence": "Added 30 assertions in tests/integration.rs; cargo test output attached."
        }),
    );
    assert!(!err, "real evidence was rejected: {text}");
    assert!(text.contains("Task #1 done"));

    let (text, err) = srv.call_tool("task_next", json!({}));
    assert!(!err, "task_next failed: {text}");
    assert!(text.contains("TASK #2"));
    let (text, err) = srv.call_tool(
        "task_done",
        json!({
            "task_id": 2,
            "evidence": "cargo test: ok. 25 passed; 0 failed; finished in 0.41s"
        }),
    );
    assert!(!err, "task_done #2 failed: {text}");

    // Wrong dod_evidence count is refused (DoD has 2 items, we send 1).
    let (text, err) = srv.call_tool(
        "work_complete",
        json!({
            "outcome_summary": "Tests shipped",
            "dod_evidence": ["cargo test: 25 passed"]
        }),
    );
    assert!(err, "work_complete with missing evidence should be refused");
    assert!(text.contains("COMPLETION REFUSED"));
    assert!(text.contains("exactly 2 entries"));

    let (text, err) = srv.call_tool(
        "work_complete",
        json!({
            "outcome_summary": "Regression suite shipped and green",
            "dod_evidence": [
                "cargo test: 25 passed; 0 failed",
                "gates exercised end-to-end by this very test"
            ]
        }),
    );
    assert!(!err, "valid work_complete was refused: {text}");
    assert!(text.contains("SESSION S001 CLOSED"));

    let (text, err) = srv.call_tool("resume", json!({}));
    assert!(!err, "resume failed: {text}");
    assert!(text.contains("No active session"));
    assert!(text.contains("S001"));
}

#[test]
fn state_survives_a_server_restart() {
    let home = TempHome::new("restart");
    {
        let mut srv = Server::spawn(home.path());
        let (text, err) = srv.call_tool(
            "work_start",
            json!({
                "goal": "Survive restarts",
                "definition_of_done": ["resume restores the session"]
            }),
        );
        assert!(!err, "work_start failed: {text}");
        let (text, err) = srv.call_tool(
            "checkpoint_save",
            json!({
                "summary": "Session opened; verifying that disk state outlives the process.",
                "next_steps": ["respawn the server", "call resume"]
            }),
        );
        assert!(!err, "checkpoint_save failed: {text}");
    } // server process exits here

    let mut srv = Server::spawn(home.path());
    let (text, err) = srv.call_tool("resume", json!({}));
    assert!(!err, "resume failed: {text}");
    assert!(text.contains("RESUMING WORK"));
    assert!(text.contains("Survive restarts"));
    assert!(text.contains("disk state outlives the process"));
}

#[test]
fn memory_save_and_recall_round_trip() {
    let home = TempHome::new("memory");
    let mut srv = Server::spawn(home.path());

    let (text, err) = srv.call_tool(
        "memory_save",
        json!({
            "name": "Coffee Prefs",
            "type": "user",
            "description": "user prefers dark roast",
            "content": "The user prefers dark roast single-origin coffee beans."
        }),
    );
    assert!(!err, "memory_save failed: {text}");
    assert!(text.contains("coffee-prefs"));

    // The memory and its index exist on disk under FABLE5_HOME.
    let memory_dir = home.path().join("memory");
    let saved = fs::read_to_string(memory_dir.join("coffee-prefs.md")).expect("memory file");
    assert!(saved.contains("type: user"));
    assert!(saved.contains("dark roast single-origin"));
    let index = fs::read_to_string(memory_dir.join("MEMORY.md")).expect("memory index");
    assert!(index.contains("[coffee-prefs](coffee-prefs.md)"));

    let (text, err) = srv.call_tool("memory_recall", json!({"query": "roast"}));
    assert!(!err, "memory_recall failed: {text}");
    assert!(text.contains("coffee-prefs.md"));
    assert!(text.contains("The user prefers dark roast single-origin coffee beans."));

    let (text, err) = srv.call_tool("memory_recall", json!({"query": "zzz-no-such-topic"}));
    assert!(!err, "memory_recall failed: {text}");
    assert!(text.contains("No memories match"));

    // A symbol-only name falls back to a timestamped slug (sanitize_name → "").
    let (text, err) = srv.call_tool(
        "memory_save",
        json!({
            "name": "!!!",
            "type": "reference",
            "description": "fallback slug check",
            "content": "Symbol-only names must still produce a valid memory file."
        }),
    );
    assert!(!err, "fallback memory_save failed: {text}");
    let fallback_exists = fs::read_dir(&memory_dir)
        .expect("memory dir")
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("memory-"));
    assert!(fallback_exists, "expected a memory-<timestamp>.md fallback file");
}
