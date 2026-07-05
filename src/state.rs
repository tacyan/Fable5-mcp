//! Persistent state: work sessions (goal / DoD / tasks / checkpoints) in
//! state.json, and file-based memory as frontmatter markdown — all under
//! `$FABLE5_HOME` (default: `./.fable5`, project-local like `.claude`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Ok(h) = env::var("FABLE5_HOME") {
        if !h.trim().is_empty() {
            return PathBuf::from(h);
        }
    }
    PathBuf::from(".fable5")
}

pub fn memory_dir() -> PathBuf {
    data_dir().join("memory")
}

fn state_path() -> PathBuf {
    data_dir().join("state.json")
}

#[derive(Serialize, Deserialize, Default)]
pub struct State {
    #[serde(default)]
    pub sessions: Vec<Session>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Session {
    pub id: String,
    pub goal: String,
    pub definition_of_done: Vec<String>,
    #[serde(default)]
    pub dod_evidence: Vec<String>,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub deliverables: Vec<String>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub checkpoints: Vec<Checkpoint>,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub outcome: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Task {
    pub id: usize,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    pub status: String, // "pending" | "in_progress" | "done"
    #[serde(default)]
    pub evidence: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Checkpoint {
    pub at: DateTime<Utc>,
    pub summary: String,
    #[serde(default)]
    pub next_steps: Vec<String>,
    #[serde(default)]
    pub open_questions: Vec<String>,
}

impl State {
    pub fn load() -> State {
        fs::read_to_string(state_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        fs::create_dir_all(data_dir()).map_err(|e| format!("cannot create data dir: {e}"))?;
        let body = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(state_path(), body).map_err(|e| format!("cannot write state: {e}"))
    }

    /// Index of the most recent unfinished session, if any.
    pub fn active_index(&self) -> Option<usize> {
        self.sessions
            .iter()
            .rposition(|s| s.completed_at.is_none())
    }
}

impl Session {
    pub fn elapsed_human(&self) -> String {
        let dur = Utc::now() - self.started_at;
        let h = dur.num_hours();
        let m = dur.num_minutes() % 60;
        if h > 0 {
            format!("{h}h {m}m")
        } else {
            format!("{m}m")
        }
    }

    pub fn done_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.status == "done").count()
    }
}

pub fn sanitize_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

pub fn save_memory(
    name: &str,
    mtype: &str,
    description: &str,
    content: &str,
) -> Result<PathBuf, String> {
    let dir = memory_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create memory dir: {e}"))?;
    let slug = {
        let s = sanitize_name(name);
        if s.is_empty() {
            format!("memory-{}", Utc::now().format("%Y%m%d%H%M%S"))
        } else {
            s
        }
    };
    let path = dir.join(format!("{slug}.md"));
    let body = format!(
        "---\nname: {slug}\ndescription: {description}\ntype: {mtype}\nupdated: {}\n---\n\n{content}\n",
        Utc::now().format("%Y-%m-%d")
    );
    fs::write(&path, body).map_err(|e| format!("cannot write memory: {e}"))?;

    // Keep MEMORY.md as a one-line-per-memory index.
    let index_path = dir.join("MEMORY.md");
    let mut lines: Vec<String> = fs::read_to_string(&index_path)
        .map(|s| s.lines().map(String::from).collect())
        .unwrap_or_default();
    let entry = format!("- [{slug}]({slug}.md) — {description}");
    let marker = format!("- [{slug}](");
    if let Some(line) = lines.iter_mut().find(|l| l.starts_with(&marker)) {
        *line = entry;
    } else {
        lines.push(entry);
    }
    fs::write(&index_path, lines.join("\n") + "\n")
        .map_err(|e| format!("cannot write memory index: {e}"))?;
    Ok(path)
}

/// Returns (file_name, content) pairs; `query` terms match name or content
/// case-insensitively (any term matches → hit).
pub fn recall_memories(query: Option<&str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(memory_dir()) else {
        return out;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let fname = e.file_name().to_string_lossy().to_string();
        if !fname.ends_with(".md") || fname == "MEMORY.md" {
            continue;
        }
        let Ok(content) = fs::read_to_string(e.path()) else {
            continue;
        };
        let hit = match query {
            Some(q) if !q.trim().is_empty() => {
                let fl = fname.to_lowercase();
                let cl = content.to_lowercase();
                q.to_lowercase()
                    .split_whitespace()
                    .any(|t| fl.contains(t) || cl.contains(t))
            }
            _ => true,
        };
        if hit {
            out.push((fname, content));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sanitize_name;

    #[test]
    fn sanitize_name_lowercases_ascii_and_hyphenates_spaces() {
        assert_eq!(sanitize_name("Design Notes V2"), "design-notes-v2");
    }

    #[test]
    fn sanitize_name_keeps_japanese_characters() {
        assert_eq!(sanitize_name("日本語のメモ"), "日本語のメモ");
        assert_eq!(sanitize_name("プロジェクト 設計"), "プロジェクト-設計");
    }

    #[test]
    fn sanitize_name_collapses_symbol_runs_into_one_hyphen() {
        assert_eq!(sanitize_name("foo -- bar__baz!!"), "foo-bar-baz");
    }

    #[test]
    fn sanitize_name_trims_leading_and_trailing_separators() {
        assert_eq!(sanitize_name("--hello world--"), "hello-world");
    }

    #[test]
    fn sanitize_name_symbol_only_input_yields_empty_string() {
        // The caller (save_memory) substitutes a timestamped fallback slug
        // when the sanitized name comes back empty.
        assert_eq!(sanitize_name("!!! ###"), "");
        assert_eq!(sanitize_name(""), "");
    }
}
