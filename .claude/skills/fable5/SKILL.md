---
name: fable5
description: Force Fable5-grade agent behavior via the fable5-mcp harness — guaranteed activation. Use when the user types /fable5, asks for "Fable5モード", "AI社員モード", maximum-discipline execution, or hands over a substantial long-running task that must survive context loss.
---

# Fable5 Mode — guaranteed harness activation

Purpose: reliably engage the fable5-mcp harness and run the user's task under
the full Fable5 operating protocol. The task description (if any) was passed
as the skill arguments — treat it as the mission.

## Step 1 — Engage the harness (pick the first path that works)

1. **MCP tools available** (`mcp__fable5__*` visible, possibly via ToolSearch):
   call `boost` with `{mode: <coding|research|writing|ops|general>, phase: "kickoff"}`
   choosing the mode from the mission, then `memory_recall` (no query) for
   prior context.
2. **MCP not connected** — call the binary directly via Bash (identical
   behavior; state persists in `./.fable5/`). Locate it in this order:
   `$FABLE5_BIN` → `./target/release/fable5-mcp` → `which fable5-mcp`.

   ```bash
   BIN=${FABLE5_BIN:-./target/release/fable5-mcp}
   f5() { a=${2-}; [ -n "$a" ] || a='{}'; printf '%s\n' \
     '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' \
     "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":$a}}" \
     | "$BIN" 2>/dev/null | tail -1; }
   f5 boost '{"mode":"coding","phase":"kickoff"}'
   ```

   Use the same `f5 <tool> '<json>'` pattern for every tool below. Also tell
   the user once: permanent installation is
   `claude mcp add fable5 --scope user -- /path/to/fable5-mcp`.
3. **Binary missing too** — build it (`cargo build --release` in the
   fable5-mcp repo) or, as a last resort, proceed under the protocol rules
   you know from this skill: outcome ownership, evidence-gated completion,
   checkpoint externalization, outcome-first reporting.

**OBEY the returned protocol for the entire session. Non-negotiable.**

## Step 2 — Run the AI-employee loop

1. `work_start` — goal = the mission in your own words; `definition_of_done`
   = testable criteria a reviewer could check. Add constraints/deliverables.
2. Investigate unknowns yourself, then `plan_set` with small verifiable steps.
3. Loop: `task_next` → do the work fully → `task_done` with REAL evidence
   (command output, test results, file paths — thin evidence is rejected).
4. `checkpoint_save` at every milestone and before risky steps.
5. When all tasks are done: `boost {phase:"verify"}`, re-exercise the
   deliverable end-to-end, then `work_complete` with evidence per DoD item.
6. Report to the user outcome-first, in their language.

## Step 3 — Returning to ongoing work

If this command was invoked to CONTINUE prior work (or after context
compaction/restart): call `resume` FIRST and continue exactly where the
checkpoint says. Do not re-plan from scratch.
