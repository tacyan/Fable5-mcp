//! Tool definitions and dispatch. Every tool result carries the discipline
//! forward: responses embed the next expected action so the protocol keeps
//! reinforcing itself across a long session.

use crate::boost;
use crate::state::{self, Checkpoint, Session, State, Task};
use chrono::Utc;
use serde_json::{json, Value};

const MIN_TASK_EVIDENCE: usize = 20;
const MIN_DOD_EVIDENCE: usize = 10;

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "boost",
            "description": "Inject the Fable5-grade operating protocol (distilled from public analyses of leaked frontier-agent system prompts). Call this FIRST for any substantial task, and again when switching phase. Forces long-horizon, evidence-driven, AI-employee behavior on any model.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["general", "coding", "research", "writing", "ops"],
                        "description": "Work domain; adds domain-specific discipline. Default: general."
                    },
                    "phase": {
                        "type": "string",
                        "enum": ["kickoff", "execute", "verify", "handoff"],
                        "description": "Current phase of the work loop; adds phase-specific rules."
                    }
                }
            }
        },
        {
            "name": "work_start",
            "description": "Open a work session (the 'work packet'): goal + testable Definition of Done, plus optional constraints and deliverables. Persists to disk so the mission survives restarts and context compaction. Starting a new session supersedes any unfinished one.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "goal": {"type": "string", "description": "The mission, in one or two sentences."},
                    "definition_of_done": {
                        "type": "array", "items": {"type": "string"},
                        "description": "Testable completion criteria. Each item will require evidence at work_complete."
                    },
                    "constraints": {"type": "array", "items": {"type": "string"}, "description": "Hard constraints (tech, scope, style, deadlines)."},
                    "deliverables": {"type": "array", "items": {"type": "string"}, "description": "Concrete artifacts to produce (files, reports, PRs)."}
                },
                "required": ["goal", "definition_of_done"]
            }
        },
        {
            "name": "plan_set",
            "description": "Register the step plan for the active session. Small, independently verifiable steps. If a plan already exists, new tasks are appended (existing tasks and their evidence are preserved).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": {"type": "string"},
                                "detail": {"type": "string", "description": "How to do it and how to verify it."}
                            },
                            "required": ["title"]
                        },
                        "description": "Ordered task list."
                    }
                },
                "required": ["tasks"]
            }
        },
        {
            "name": "task_next",
            "description": "Get the next task to work on (marks it in_progress). Work it to completion, gather evidence, then call task_done. One task at a time.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "task_done",
            "description": "Mark a task complete WITH EVIDENCE (command output, test results, file paths, screenshots). Thin or vague evidence is rejected — this is the verification gate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task_id": {"type": "integer", "description": "Id from plan_set / task_next."},
                    "evidence": {"type": "string", "description": "Concrete proof the task is done, reproducible by a skeptical reviewer."}
                },
                "required": ["task_id", "evidence"]
            }
        },
        {
            "name": "checkpoint_save",
            "description": "Persist a checkpoint (what is done, what comes next, open questions). Survives restarts and context compaction — save at every milestone and before risky steps.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "summary": {"type": "string", "description": "Narrative of where the work stands, written for a reader with zero context."},
                    "next_steps": {"type": "array", "items": {"type": "string"}, "description": "Ordered next actions."},
                    "open_questions": {"type": "array", "items": {"type": "string"}, "description": "Unresolved questions or risks."}
                },
                "required": ["summary", "next_steps"]
            }
        },
        {
            "name": "resume",
            "description": "Restore full working context after a restart, a new session, or context compaction: mission, plan status, latest checkpoint, and the operating protocol. Call this FIRST when returning to ongoing work.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "standup",
            "description": "Generate an AI-employee style progress report for the active session: goal, progress, evidence, latest checkpoint, next steps.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "work_complete",
            "description": "Close the active session. REFUSED unless every task is done and every Definition-of-Done item has its own evidence. This is the final quality gate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "outcome_summary": {"type": "string", "description": "What was achieved, outcome-first."},
                    "dod_evidence": {
                        "type": "array", "items": {"type": "string"},
                        "description": "Evidence per Definition-of-Done item, in the same order as work_start."
                    }
                },
                "required": ["outcome_summary", "dod_evidence"]
            }
        },
        {
            "name": "memory_save",
            "description": "Save a durable fact to persistent file-based memory (frontmatter markdown + MEMORY.md index). Use for user preferences, feedback/corrections, project constraints, and key references — not for things the repo already records.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Short kebab-case slug; same name overwrites (update)."},
                    "type": {"type": "string", "enum": ["user", "feedback", "project", "reference"], "description": "user=who the user is; feedback=guidance they gave; project=ongoing work context; reference=external pointer."},
                    "description": {"type": "string", "description": "One-line summary used for recall relevance."},
                    "content": {"type": "string", "description": "The fact. For feedback/project include why it matters and how to apply it."}
                },
                "required": ["name", "type", "description", "content"]
            }
        },
        {
            "name": "memory_recall",
            "description": "Recall persistent memories. Call at the start of related work. Optional query filters by keyword (matches name or content); omit to list everything.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Keywords, any-term match, case-insensitive."}
                }
            }
        }
    ])
}

pub fn call_tool(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "boost" => tool_boost(args),
        "work_start" => tool_work_start(args),
        "plan_set" => tool_plan_set(args),
        "task_next" => tool_task_next(),
        "task_done" => tool_task_done(args),
        "checkpoint_save" => tool_checkpoint_save(args),
        "resume" => tool_resume(),
        "standup" => tool_standup(),
        "work_complete" => tool_work_complete(args),
        "memory_save" => tool_memory_save(args),
        "memory_recall" => tool_memory_recall(args),
        other => Err(format!("unknown tool: {other}")),
    }
}

// ---------- helpers ----------

fn get_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn get_arr(args: &Value, key: &str) -> Vec<String> {
    args.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn numbered(items: &[String]) -> String {
    items
        .iter()
        .enumerate()
        .map(|(i, s)| format!(" {}. {}", i + 1, s))
        .collect::<Vec<_>>()
        .join("\n")
}

fn no_session_err() -> String {
    "No active work session. Call work_start (new mission) or resume (check for prior state) first.".to_string()
}

fn task_line(t: &Task) -> String {
    let mark = match t.status.as_str() {
        "done" => "[x]",
        "in_progress" => "[>]",
        _ => "[ ]",
    };
    let mut line = format!(" {mark} #{} {}", t.id, t.title);
    if let Some(ev) = &t.evidence {
        let snippet: String = ev.chars().take(90).collect();
        let ellipsis = if ev.chars().count() > 90 { "…" } else { "" };
        line.push_str(&format!("\n      evidence: {snippet}{ellipsis}"));
    }
    line
}

fn session_brief(s: &Session) -> String {
    let mut out = format!(
        "SESSION {} (started {}, {} elapsed)\nGOAL: {}\n\nDEFINITION OF DONE:\n{}",
        s.id,
        s.started_at.format("%Y-%m-%d %H:%M UTC"),
        s.elapsed_human(),
        s.goal,
        numbered(&s.definition_of_done)
    );
    if !s.constraints.is_empty() {
        out.push_str(&format!("\n\nCONSTRAINTS:\n{}", numbered(&s.constraints)));
    }
    if !s.deliverables.is_empty() {
        out.push_str(&format!("\n\nDELIVERABLES:\n{}", numbered(&s.deliverables)));
    }
    if s.tasks.is_empty() {
        out.push_str("\n\nPLAN: (not registered yet — call plan_set)");
    } else {
        out.push_str(&format!(
            "\n\nPLAN ({}/{} done):\n{}",
            s.done_count(),
            s.tasks.len(),
            s.tasks.iter().map(task_line).collect::<Vec<_>>().join("\n")
        ));
    }
    if let Some(cp) = s.checkpoints.last() {
        out.push_str(&format!(
            "\n\nLATEST CHECKPOINT ({}):\n{}\nNEXT STEPS:\n{}",
            cp.at.format("%Y-%m-%d %H:%M UTC"),
            cp.summary,
            numbered(&cp.next_steps)
        ));
        if !cp.open_questions.is_empty() {
            out.push_str(&format!(
                "\nOPEN QUESTIONS:\n{}",
                numbered(&cp.open_questions)
            ));
        }
    }
    out
}

// ---------- tools ----------

fn tool_boost(args: &Value) -> Result<String, String> {
    let mode = get_str(args, "mode").unwrap_or_else(|| "general".into());
    let phase = get_str(args, "phase");
    Ok(boost::compose(&mode, phase.as_deref()))
}

fn tool_work_start(args: &Value) -> Result<String, String> {
    let goal = get_str(args, "goal").ok_or("`goal` is required.")?;
    let dod = get_arr(args, "definition_of_done");
    if dod.is_empty() {
        return Err(
            "`definition_of_done` is required: give at least one TESTABLE completion criterion (something a reviewer could check)."
                .into(),
        );
    }
    let constraints = get_arr(args, "constraints");
    let deliverables = get_arr(args, "deliverables");

    let mut st = State::load();
    let mut superseded = None;
    if let Some(i) = st.active_index() {
        st.sessions[i].completed_at = Some(Utc::now());
        st.sessions[i].outcome = Some("(superseded by a new session before completion)".into());
        superseded = Some(st.sessions[i].id.clone());
    }
    let id = format!("S{:03}", st.sessions.len() + 1);
    let session = Session {
        id: id.clone(),
        goal,
        definition_of_done: dod,
        dod_evidence: Vec::new(),
        constraints,
        deliverables,
        tasks: Vec::new(),
        checkpoints: Vec::new(),
        started_at: Utc::now(),
        completed_at: None,
        outcome: None,
    };
    st.sessions.push(session);
    st.save()?;
    let brief = session_brief(st.sessions.last().unwrap());

    let mut out = format!(
        "■ WORK SESSION {id} OPENED — you are on the clock.\n\n{brief}\n\n{}\n\nNEXT ACTION: investigate what you need, then register the step plan with plan_set.\nState persists in {} — it survives restarts and context compaction.",
        boost::phase_block("kickoff"),
        state::data_dir().join("state.json").display()
    );
    if let Some(old) = superseded {
        out.push_str(&format!(
            "\n\nNote: unfinished session {old} was superseded by this one."
        ));
    }
    Ok(out)
}

fn tool_plan_set(args: &Value) -> Result<String, String> {
    let tasks_json = args
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or("`tasks` (array of {title, detail?}) is required.")?;
    if tasks_json.is_empty() {
        return Err("`tasks` must not be empty.".into());
    }

    let mut st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    let next_id = st.sessions[idx]
        .tasks
        .iter()
        .map(|t| t.id)
        .max()
        .unwrap_or(0)
        + 1;
    let mut added = 0usize;
    for (i, t) in tasks_json.iter().enumerate() {
        let title = t
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(format!("tasks[{i}].title is required."))?;
        let detail = t
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        st.sessions[idx].tasks.push(Task {
            id: next_id + i,
            title: title.to_string(),
            detail,
            status: "pending".into(),
            evidence: None,
            updated_at: Utc::now(),
        });
        added += 1;
    }
    st.save()?;
    let s = &st.sessions[idx];
    Ok(format!(
        "■ PLAN REGISTERED — {added} task(s) added ({} total).\n\n{}\n\nNEXT ACTION: call task_next and start executing. One task at a time; evidence at every task_done.",
        s.tasks.len(),
        s.tasks.iter().map(task_line).collect::<Vec<_>>().join("\n")
    ))
}

fn tool_task_next() -> Result<String, String> {
    let mut st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    if st.sessions[idx].tasks.is_empty() {
        return Err("No plan registered yet. Call plan_set first.".into());
    }
    // Resume an in-progress task before starting a new one.
    let pos = st.sessions[idx]
        .tasks
        .iter()
        .position(|t| t.status == "in_progress")
        .or_else(|| {
            st.sessions[idx]
                .tasks
                .iter()
                .position(|t| t.status == "pending")
        });
    let Some(pos) = pos else {
        let s = &st.sessions[idx];
        return Ok(format!(
            "All {} tasks are done. Move to the verify phase:\n\n{}\n\nThen close with work_complete (evidence per DoD item).",
            s.tasks.len(),
            boost::phase_block("verify")
        ));
    };
    st.sessions[idx].tasks[pos].status = "in_progress".into();
    st.sessions[idx].tasks[pos].updated_at = Utc::now();
    st.save()?;
    let s = &st.sessions[idx];
    let t = &s.tasks[pos];
    let mut out = format!(
        "▶ TASK #{} ({} of {}): {}\n",
        t.id,
        s.done_count() + 1,
        s.tasks.len(),
        t.title
    );
    if !t.detail.is_empty() {
        out.push_str(&format!("   {}\n", t.detail));
    }
    out.push_str(
        "\nRules: finish this task fully before touching anything else. Gather concrete evidence (command output, test results, file paths) as you go, then call task_done. If this task completes a milestone or precedes a risky step, checkpoint_save first.",
    );
    Ok(out)
}

fn tool_task_done(args: &Value) -> Result<String, String> {
    let task_id = args
        .get("task_id")
        .and_then(Value::as_u64)
        .ok_or("`task_id` (integer) is required.")? as usize;
    let evidence = get_str(args, "evidence").ok_or(
        "`evidence` is required. Provide concrete proof: command output, test results, file paths, screenshots.",
    )?;
    if evidence.chars().count() < MIN_TASK_EVIDENCE {
        return Err(format!(
            "EVIDENCE REJECTED — too thin ({} chars). This gate exists so \"should work\" never counts as done. Provide reproducible proof: the command you ran and its output, test results, or the exact files produced. Then call task_done again.",
            evidence.chars().count()
        ));
    }

    let mut st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    let pos = st.sessions[idx]
        .tasks
        .iter()
        .position(|t| t.id == task_id)
        .ok_or(format!("No task with id {task_id} in the active session."))?;
    if st.sessions[idx].tasks[pos].status == "done" {
        return Err(format!("Task #{task_id} is already done."));
    }
    st.sessions[idx].tasks[pos].status = "done".into();
    st.sessions[idx].tasks[pos].evidence = Some(evidence);
    st.sessions[idx].tasks[pos].updated_at = Utc::now();
    st.save()?;

    let s = &st.sessions[idx];
    let done = s.done_count();
    let total = s.tasks.len();
    let next = s.tasks.iter().find(|t| t.status != "done");
    let mut out = format!(
        "✔ Task #{task_id} done — {done}/{total} complete.\n"
    );
    match next {
        Some(t) => out.push_str(&format!(
            "NEXT: task #{} \"{}\" — call task_next to start it. If you just crossed a milestone, checkpoint_save first.",
            t.id, t.title
        )),
        None => out.push_str(
            "All tasks complete. NEXT: switch to the verify phase (boost {phase:\"verify\"}), re-test the deliverable end-to-end, then close with work_complete.",
        ),
    }
    Ok(out)
}

fn tool_checkpoint_save(args: &Value) -> Result<String, String> {
    let summary = get_str(args, "summary").ok_or(
        "`summary` is required: narrate where the work stands for a reader with ZERO context.",
    )?;
    if summary.chars().count() < 30 {
        return Err(
            "Checkpoint summary too thin. Write it for a reader with zero context: what was the mission, what is done, what changed, what is risky.".into(),
        );
    }
    let next_steps = get_arr(args, "next_steps");
    if next_steps.is_empty() {
        return Err("`next_steps` is required: ordered concrete next actions.".into());
    }
    let open_questions = get_arr(args, "open_questions");

    let mut st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    st.sessions[idx].checkpoints.push(Checkpoint {
        at: Utc::now(),
        summary,
        next_steps,
        open_questions,
    });
    st.save()?;
    let n = st.sessions[idx].checkpoints.len();
    Ok(format!(
        "✔ Checkpoint #{n} saved. If context is compacted or the session restarts, call resume to restore everything. Continue with task_next."
    ))
}

fn tool_resume() -> Result<String, String> {
    let st = State::load();
    match st.active_index() {
        Some(idx) => {
            let s = &st.sessions[idx];
            Ok(format!(
                "■ RESUMING WORK — context restored from disk.\n\n{}\n\n{}\n\nNEXT ACTION: continue exactly where the checkpoint/next-steps say — normally task_next.",
                session_brief(s),
                boost::compose("general", Some("execute"))
            ))
        }
        None => {
            let last = st.sessions.iter().rev().find(|s| s.completed_at.is_some());
            match last {
                Some(s) => Ok(format!(
                    "No active session. Last completed session:\n\nSESSION {} — {}\nOUTCOME: {}\n\nStart new work with work_start.",
                    s.id,
                    s.goal,
                    s.outcome.as_deref().unwrap_or("(none recorded)")
                )),
                None => Ok(
                    "No sessions on record. Start with boost (protocol) and work_start (mission + Definition of Done)."
                        .into(),
                ),
            }
        }
    }
}

fn tool_standup() -> Result<String, String> {
    let st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    let s = &st.sessions[idx];
    Ok(format!(
        "■ STANDUP REPORT — {}\n\n{}\n\nRender this for the user in their language, outcome-first.",
        Utc::now().format("%Y-%m-%d %H:%M UTC"),
        session_brief(s)
    ))
}

fn tool_work_complete(args: &Value) -> Result<String, String> {
    let outcome = get_str(args, "outcome_summary").ok_or("`outcome_summary` is required.")?;
    let evidence = get_arr(args, "dod_evidence");

    let mut st = State::load();
    let idx = st.active_index().ok_or_else(no_session_err)?;
    {
        let s = &st.sessions[idx];
        let pending: Vec<String> = s
            .tasks
            .iter()
            .filter(|t| t.status != "done")
            .map(|t| format!("#{} {}", t.id, t.title))
            .collect();
        if !pending.is_empty() {
            return Err(format!(
                "COMPLETION REFUSED — {} task(s) still open:\n{}\n\nFinish them (task_next → task_done with evidence) or explain-and-close them via task_done, then retry work_complete.",
                pending.len(),
                numbered(&pending)
            ));
        }
        if s.tasks.is_empty() {
            return Err(
                "COMPLETION REFUSED — no plan was ever registered. A mission without executed, evidenced steps cannot be closed. Call plan_set, do the work, then retry.".into(),
            );
        }
        let n = s.definition_of_done.len();
        if evidence.len() != n {
            return Err(format!(
                "COMPLETION REFUSED — `dod_evidence` must have exactly {n} entries (one per Definition-of-Done item, in order). You sent {}.\n\nDoD:\n{}",
                evidence.len(),
                numbered(&s.definition_of_done)
            ));
        }
        if let Some(i) = evidence
            .iter()
            .position(|e| e.chars().count() < MIN_DOD_EVIDENCE)
        {
            return Err(format!(
                "COMPLETION REFUSED — evidence for DoD item {} is too thin: \"{}\". Provide reproducible proof.",
                i + 1,
                evidence[i]
            ));
        }
    }
    st.sessions[idx].dod_evidence = evidence.clone();
    st.sessions[idx].outcome = Some(outcome.clone());
    st.sessions[idx].completed_at = Some(Utc::now());
    st.save()?;

    let s = &st.sessions[idx];
    let pairs = s
        .definition_of_done
        .iter()
        .zip(evidence.iter())
        .enumerate()
        .map(|(i, (d, e))| format!(" {}. {d}\n    evidence: {e}", i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "■ SESSION {} CLOSED — all gates passed.\n\nOUTCOME: {outcome}\n\nDoD VERIFICATION:\n{pairs}\n\nTasks: {}/{} done · duration: {}\n\n{}\n",
        s.id,
        s.done_count(),
        s.tasks.len(),
        s.elapsed_human(),
        boost::phase_block("handoff")
    ))
}

fn tool_memory_save(args: &Value) -> Result<String, String> {
    let name = get_str(args, "name").ok_or("`name` is required.")?;
    let mtype = get_str(args, "type").ok_or("`type` is required.")?;
    if !["user", "feedback", "project", "reference"].contains(&mtype.as_str()) {
        return Err("`type` must be one of: user, feedback, project, reference.".into());
    }
    let description = get_str(args, "description").ok_or("`description` is required.")?;
    let content = get_str(args, "content").ok_or("`content` is required.")?;
    let path = state::save_memory(&name, &mtype, &description, &content)?;
    Ok(format!(
        "✔ Memory saved: {} ({mtype}) → {}\nIt will be recalled by memory_recall in future sessions. Apply it silently in your work — do not announce \"according to my memory\".",
        name,
        path.display()
    ))
}

fn tool_memory_recall(args: &Value) -> Result<String, String> {
    let query = get_str(args, "query");
    let hits = state::recall_memories(query.as_deref());
    if hits.is_empty() {
        return Ok(match query {
            Some(q) => format!("No memories match \"{q}\"."),
            None => "No memories saved yet. Save durable facts with memory_save as you learn them.".into(),
        });
    }
    let mut out = format!("■ {} memor{} recalled:\n", hits.len(), if hits.len() == 1 { "y" } else { "ies" });
    for (name, content) in hits {
        let capped: String = content.chars().take(2000).collect();
        let ellipsis = if content.chars().count() > 2000 { "\n…(truncated)" } else { "" };
        out.push_str(&format!("\n--- {name} ---\n{capped}{ellipsis}\n"));
    }
    out.push_str("\nApply these silently; never say \"based on my memories\".");
    Ok(out)
}
