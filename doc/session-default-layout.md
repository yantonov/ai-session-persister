# Default session storage layout

All three harnesses store every session on local disk as append-only JSONL. Nothing is
synced to a server. Paths below are relative to `$HOME`.

Facts in this document were measured on 2026-11-08 on a Windows machine. Record types and
subagent storage were checked on 2026-12-30.

## Claude Code

### Location

```
~/.claude/projects/<encoded-cwd>/<session-uuid>.jsonl
~/.claude/projects/<encoded-cwd>/<session-uuid>/subagents/agent-<hash>.jsonl
~/.claude/projects/<encoded-cwd>/<session-uuid>/subagents/agent-<hash>.meta.json
~/.claude/projects/<encoded-cwd>/memory/MEMORY.md
```

`<session-uuid>` is a UUID v4. `<encoded-cwd>` is the working directory with every
non-alphanumeric character replaced by `-`. The encoding is lossy: a real `-` and a
path separator produce the same character, and `.` is also replaced.

With `<username>` standing for the home directory user name:

```
C:\Users\<username>\Development\git\cli  ->  C--Users-<username>-Development-git-cli
```

Read `cwd` from the records instead of decoding the directory name. Claude Code
repeats `cwd` on every record.

### Measured

- 44 project directories
- 202 top-level session files
- 43 subagent files
- 119 MB total
- oldest session 2026-10-10, newest 2026-11-08

### Related stores in the same tree

| Path | Content |
|---|---|
| `~/.claude/history.jsonl` | Global prompt history, 3348 lines on this machine. Not per-session. |
| `~/.claude/file-history/<session-uuid>/` | Pre-edit file backups, 35 directories. |
| `~/.claude/session-env/<session-uuid>/` | Empty directories on this machine. |
| `~/.claude/projects/<encoded-cwd>/memory/` | Per-project agent memory. |

### Record shape

Flat records, one JSON object per line, linked by `uuid` and `parentUuid`. Each
record has a `type` field (`user`, `assistant`, `system`, and metadata types such as
`mode`, `permission-mode`, `file-history-snapshot`). Message records carry a nested
`message` object.

```json
{"parentUuid":null,"isSidechain":false,"type":"user","message":{"role":"user","content":"..."},
 "uuid":"7f0a6f48-...","timestamp":"2026-10-30T14:11:56.519Z","cwd":"C:\\Users\\<username>\\...",
 "sessionId":"c4edc12a-...","version":"2.1.314"}
```

One model response can be written as several `assistant` rows. They share `message.id` and
repeat the same `message.usage`.

Records seen in versions 2.1.332 to 2.1.358 that matter for normalization:

| `type` | Content |
|---|---|
| `ai-title` | Session title in `aiTitle`. Repeated through the file. |
| `attachment` | Injected context, linked by `uuid`/`parentUuid`. |
| `api-request-shape` | `shape.system` and `shape.tools`: the system prompt and the tool definitions. |
| `api-request-blob` | `message` objects sent to the API. Their tool calls and results are also in the transcript. |
| `cost-state` | Cost, duration and per-model usage totals. |

A subagent file repeats the parent's `sessionId` on its records and identifies itself with
`agentId`.

## Pi

### Location

```
~/.pi/agent/sessions/--<encoded-cwd>--/<ISO-timestamp>_<session-id>.jsonl
```

`<session-id>` is a UUID by default, or a caller-supplied value from the SDK or
`--session-id`. `<encoded-cwd>` is the working directory with the leading separator
stripped and `/`, `\`, `:` replaced by `-`. Dots are preserved, so this encoding
differs from the Claude Code encoding for the same directory.

```
C:\Users\<username>\Development\git\cli\session-analyzer
  ->  --C--Users-<username>-Development-git-cli-session-analyzer--
```

Read `cwd` from the session header instead of decoding the directory name.

### Measured

- 87 project directories
- 448 session files
- 144 MB total
- oldest session 2026-10-04, newest 2026-11-08

### Live session handles

During a run Pi exports `PI_SESSION_FILE` (absolute path to the JSONL) and
`PI_SESSION_ID`.

### Record shape

Version 3 JSONL. Entries form a tree through `id` and `parentId`, so one file holds
branches, compactions, and session metadata. The first line is a session header
without `id` or `parentId`.

```json
{"type":"session","version":3,"id":"01a1bc0f-...","timestamp":"2026-11-08T16:48:26.256Z",
 "cwd":"C:\\Users\\<username>\\Development\\git\\cli\\session-analyzer"}
```

A forked or cloned session also has `parentSession`, the path of the original file.

A tool result is a `message` entry with role `toolResult`. `toolCallId`, `toolName` and
`isError` are on the message, not on its content blocks.

Entry types: `message`, `model_change`, `thinking_level_change`, `usage`, `compaction`,
`context_edit`, `branch_summary`, `custom`, `custom_message`, `label`, `session_info`.
Version 1 files are linear and version 2 files use the same tree layout as version 3;
both migrate to version 3 on load.

## Codex

### Location

```
~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-<timestamp>-<session-id>.jsonl
```

The directory path is the local date of the session, not the value of `cwd`. There is
no working-directory encoding anywhere in the path, so the same project produces files
under many date directories. `<session-id>` is a UUID.

Read `cwd` from the `session_meta` payload on the first line.

### Measured

- 41 session files
- 17 MB total
- oldest session 2026-06-15, newest 2026-09-29
- 4 date directories: 2026-06-15 to 2026-06-17, then a gap, then 2026-09-29

The corpus is smaller and much older than the other two harnesses, and it stops well
before the present day.

### Related stores in the same directory

| Path | Content |
|---|---|
| `~/.codex/session_index.jsonl` | `id` -> `thread_name` and `updated_at`, one line per session. The display name lives here, not in the rollout file. |
| `~/.codex/history.jsonl` | Global prompt history, `session_id`, `ts`, `text`. Not per-session. |
| `~/.codex/thread_history_1.sqlite` | Thread history, 3.6 MB. |
| `~/.codex/state_5.sqlite` | Application state, 548 KB. |
| `~/.codex/logs_2.sqlite` | Logs, 4.3 MB. |
| `~/.codex/memories_1.sqlite`, `goals_1.sqlite`, `queue_1.sqlite` | Smaller stores, 45 KB or less. |

Other subdirectories under `~/.codex` (`plugins`, `skills`, `rules`, `app-server-*`,
`cache`, `log`, `tmp`) are configuration and runtime state, not transcripts.

### Record shape

One JSON object per line with a common envelope of `timestamp`, `ordinal`, `type`, and
`payload`. The first line is always `session_meta`.

```json
{"timestamp":"2026-06-15T14:46:19.744Z","ordinal":0,"type":"session_meta",
 "payload":{"session_id":"019ecbbb-...","id":"019ecbbb-...","cwd":"C:\\Users\\<username>\\...",
 "originator":"Codex Desktop","cli_version":"0.140.0-alpha.2","source":"vscode",
 "model_provider":"openai","git":{},"base_instructions":{"text":"You are Codex, ..."}}}
```

Top-level `type` values, and the `payload.type` values they carry:

| `type` | `payload.type` | Content |
|---|---|---|
| `session_meta` | - | Session header. `session_id`, `cwd`, `originator`, `cli_version`, `source`, `model_provider`, `git`, `base_instructions.text`, `dynamic_tools`, `history_mode`. |
| `response_item` | `message` | Message with `role` (`developer`, `user`, `assistant`, `system`) and `content[]`. Developer-role messages carry the injected permissions and sandbox instructions. |
| `response_item` | `reasoning` | Reasoning summary and `encrypted_content`. The plaintext reasoning is normally absent; `content` is `null`. |
| `response_item` | `function_call` / `function_call_output` | Tool call and result, linked by `call_id`. Arguments are a JSON string. |
| `response_item` | `custom_tool_call` / `custom_tool_call_output` | Patch-style tool call (`apply_patch`) and result, linked by `call_id`. |
| `event_msg` | `task_started` / `task_complete` | Turn boundaries with `turn_id`. `task_started` carries `model_context_window`; `task_complete` carries `last_agent_message`. |
| `event_msg` | `token_count` | Cumulative and last-request token usage. |
| `event_msg` | `item_completed` | Completed conversation items such as `UserMessage`. |
| `turn_context` | - | Per-turn environment: `cwd`, `workspace_roots`, `model`, `approval_policy`, `sandbox_policy`, `effort`, `timezone`, `current_date`, `personality`. |

Record counts from one representative 6-turn file: 190 `response_item`, 100
`event_msg`, 6 `turn_context`, 1 `session_meta`.

## Differences that matter

1. **Every working-directory encoding is lossy.** Claude Code and Pi both encode `cwd`
   into a directory name that cannot be decoded back. Never decode the directory name;
   read `cwd` from the file contents.
2. **Codex does not group by project at all.** Codex groups by local date, so a
   per-project view has to be built by reading `cwd` out of every file. This is the only
   harness where the directory name carries no project information.
3. **Pi storage is relocatable.** `--session-dir`, `PI_CODING_AGENT_SESSION_DIR`, and
   the `sessionDir` setting change the root. `PI_CODING_AGENT_DIR` moves the whole
   agent directory. `--no-session` skips persistence entirely.
4. **Claude Code prunes old transcripts.** A cleanup pass controlled by
   `cleanupPeriodDays` removes old sessions. `~/.claude/.last-cleanup` holds the last
   run (2026-11-07 on this machine); retention is currently about one month. "All
   sessions" therefore means "all sessions not yet pruned".
5. **Subagent transcripts are stored differently.** Claude Code writes them to a
   `subagents/` directory under the parent session. Pi has no subagent files: subagent
   work lands either in the same session tree or in separate top-level sessions. Codex
   writes a separate rollout file whose `session_meta` has `parent_thread_id`. In most of
   those files `session_id` differs from `id`; `id` identifies the thread itself.
6. **The schemas share nothing.** Claude Code records are flat, linked by
   `uuid`/`parentUuid`. Pi records are a typed tree linked by `id`/`parentId`. Codex
   records are an envelope plus payload, linked by `call_id` and `turn_id` and ordered by
   `ordinal`. A common model needs one normalizer per harness, not a shared parser.
7. **The system prompt is stored in three different places.** Codex holds the base
   instructions verbatim in `session_meta.base_instructions.text`. Pi stores the prompt as
   `system` message sections. Recent Claude Code versions store it in
   `api-request-shape` records; in transcripts without them, loaded guidance has to be
   inferred from attachments and tool context.

## Confirmation command

```bash
ls -d ~/.claude/projects/*/ | wc -l      # Claude Code project directories
find ~/.claude/projects -name '*.jsonl' | wc -l
ls -d ~/.pi/agent/sessions/*/ | wc -l    # Pi project directories
find ~/.pi/agent/sessions -name '*.jsonl' | wc -l
ls -d ~/.codex/sessions/*/*/*/ | wc -l   # Codex date directories
find ~/.codex/sessions -name '*.jsonl' | wc -l
```
