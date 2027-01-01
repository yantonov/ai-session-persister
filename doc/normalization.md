# Normalization rules

How transcripts become rows in the [schema](schema.md).

One normalizer per harness, no shared parser. Record shapes are in
[`session-default-layout.md`](session-default-layout.md).

Common rules:

- Identity comes from the transcript, never from the hook payload.
- Tool results link to calls by the harness call id, never by position.
- Both `hook` and `ingest` keep a final line without a newline only if it parses as a
  complete JSON object. A later capture picks up a partial line once it is complete.
- Unknown record types produce a record and no event. They are never an error.

| | Claude Code | Codex | Pi |
|---|---|---|---|
| `external_id` | `sessionId`; for a subagent file, `agentId` | `session_meta.id` | header `id` |
| `parent_external_id` | for a subagent file, `sessionId` | `session_meta.parent_thread_id` | from header `parentSession`, see [Parent sessions](#parent-sessions) |
| `cwd` | first `cwd` on a record | `session_meta.cwd` | header `cwd` |
| `title` | see [Titles](#titles) | see [Titles](#titles) | see [Titles](#titles) |
| `model` | `message.model` | `turn_context.model` | `message.model` |
| usage | `message.usage`, once per `message.id` | `token_count.info.last_token_usage` | `message.usage` |
| tool result | `tool_result` block | `*_output` payload | whole message with role `toolResult`; `toolCallId` and `isError` are on the message |

Details of the events:

- Reasoning is only in the records. It has no event.
- A `message` event without text carries the token usage of a response. Claude Code and Pi
  need it for responses without text. Codex reports usage in separate `token_count` records,
  so each new count is such an event.
- Checkpoints come from `isCompactSummary` messages in Claude Code, `compacted` records in
  Codex, and `compaction` and `branch_summary` entries in Pi.
- A prompt that the user types while Claude Code is working is an `attachment` record of type
  `queued_command` with `origin.kind` `human`. It is a `message` with role `user`. Other
  attachments, such as queued task notifications, have no event.
- Images and documents in a message or tool result have a placeholder in `text`, such as
  `[image: image/png]`, and so have Claude Code tool references, such as
  `[tool_reference: Monitor]`. The file itself is in the record; [`session files`](cli.md) saves
  it. An image that is only a link has the type `unknown`.
- The Claude Code model name `<synthetic>` marks messages that no model wrote. It is ignored.

## Titles

The first source that has a title wins:

1. The title set by the harness:
   - Claude Code: the last `ai-title.aiTitle`.
   - Codex: `thread_name` in `~/.codex/session_index.jsonl`, for the session's `id`. An id
     can appear several times; the last line is current. A missing or unreadable index is
     not an error.
   - Pi: the last `session_info.name`.
2. The first line of the first user message with text, cut to 80 characters. For Codex it comes from
   the first `event_msg` / `item_completed` record whose item is a `UserMessage`, because
   messages with role `user` can hold context that Codex injected. In Claude Code, messages
   with `isMeta` and compaction summaries are skipped.
3. Otherwise the title is empty.

Every capture sets the title again, so a title that is written after the first capture is
picked up by a later one.

## Parent sessions

Subagents and forks are separate sessions, each stored in full as its transcript has it.
`parent_external_id` only records where they came from.

Pi stores the parent as a file path. The id is looked up in `sessions.source_path` first,
then read from the header of that file. If neither works, the parent that an earlier capture of
the same session found is kept. Otherwise `parent_external_id` is empty.

## Known limitation

A session is identified by provider and session id. Pi accepts custom ids, so two Pi sessions
in different projects can have the same one. The one captured last replaces the other.

## Traps

Each of these needs a fixture:

- **Claude subagent files carry the parent's `sessionId`.** Used as identity, it would
  replace the parent session with the subagent.
- **Codex `session_id` is not always the thread's own id.** It can differ
  from `id` in subagent threads.
- **Claude repeats usage on every row of a response.** Summing
  rows overstates tokens and cost.
- **Claude `api-request-blob` records replay messages** already in the transcript. They
  have a `message` with a role, and must not become events.
- **Codex also reports conversation items as `event_msg`** records. Only `response_item`
  becomes a message, so nothing is counted twice.
- **Codex item ids are often absent.** Nothing may depend on them.
