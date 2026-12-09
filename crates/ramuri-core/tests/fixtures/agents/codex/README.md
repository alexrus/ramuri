# Codex rollout fixtures

Inputs of `tests/agents_codex_transcript.rs`. Each file is one Codex rollout
(`sessions/**/rollout-*.jsonl`), trimmed to the lines a test needs.

Anonymised by construction: fixed fake UUIDs (`00000000-0000-4000-8000-…`), no
user or account ids, no `base_instructions`, no encrypted or reasoning content,
every path under `/w/repo`, neutral prompt and reply text.

- `paginated_done.jsonl`, `paginated_working.jsonl`, `guardian.jsonl`: line
  order and field shapes copied from real paginated-mode rollouts (Codex
  0.173 / 0.174), values replaced. `paginated_working` is `paginated_done`
  without its `token_count` and `task_complete` lines.
- `interrupted.jsonl`, `question.jsonl`, `pending_tool.jsonl`,
  `apply_patch.jsonl`, `child_spawn.jsonl`: hand-written in the same paginated
  shapes, with the tool calls (`exec_command`, `shell`, `request_user_input`,
  `apply_patch`) and `thread_spawn` source described by the Codex source.
- `question_async.jsonl`, `question_async_answered.tail`: `question.jsonl`'s
  turn with a `request_user_input_async` call instead, shapes copied from a
  real Codex 0.170 rollout (`title` and bare option strings, an `AgentMessage`
  with `delivery: "async"`, an immediate `{"accepted":true}` output, then
  `task_complete`). The `.tail` is the next user turn that answers it.
- `legacy_turn.jsonl`: hand-written from legacy shapes (`event_msg`
  `user_message` / `agent_message`, no `item_completed`); same turn as
  `paginated_done.jsonl`.
- `desktop_exec.jsonl`: hand-written from the desktop app's "code mode"
  shapes: `custom_tool_call` `exec` (JS input), `function_call` `wait`, and
  the real commands and MCP calls as `event_msg` `item_completed` items
  (`CommandExecution`, `McpToolCall`), with `Reasoning` / `Extension` items.
