# Database schema

One SQLite database holds the sessions of all harnesses: three tables and one view.
[`normalization.md`](normalization.md) says how each harness fills them.

## Definition

```sql
PRAGMA user_version = 1;

CREATE TABLE sessions (
    id                 INTEGER PRIMARY KEY,
    provider           TEXT NOT NULL CHECK (provider IN ('claude', 'codex', 'pi')),
    external_id        TEXT NOT NULL,
    cwd                TEXT,
    parent_external_id TEXT,
    title              TEXT,
    model              TEXT,
    started_at         TEXT,
    updated_at         TEXT,
    source_path        TEXT NOT NULL,
    UNIQUE (provider, external_id)
);

CREATE TABLE records (
    session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    line_no    INTEGER NOT NULL,
    raw        TEXT NOT NULL,
    PRIMARY KEY (session_id, line_no)
);

CREATE TABLE events (
    session_id       INTEGER NOT NULL,
    line_no          INTEGER NOT NULL,
    block_no         INTEGER NOT NULL,
    kind             TEXT NOT NULL
                     CHECK (kind IN ('message', 'tool_call', 'tool_result', 'checkpoint')),
    timestamp        TEXT,
    role             TEXT,
    text             TEXT,
    model            TEXT,
    usage_json       TEXT,
    native_id        TEXT,
    native_parent_id TEXT,
    tool_call_id     TEXT,
    tool_name        TEXT,
    is_error         INTEGER,
    PRIMARY KEY (session_id, line_no, block_no),
    FOREIGN KEY (session_id, line_no)
        REFERENCES records(session_id, line_no) ON DELETE CASCADE
);

CREATE INDEX events_tool_call ON events (session_id, tool_call_id);

CREATE VIEW tool_calls AS
SELECT c.session_id, c.tool_call_id, c.tool_name,
       c.text AS arguments, r.text AS result, r.is_error,
       c.timestamp AS started_at, r.timestamp AS completed_at
FROM events c
LEFT JOIN events r
       ON r.session_id = c.session_id
      AND r.tool_call_id = c.tool_call_id
      AND r.kind = 'tool_result'
WHERE c.kind = 'tool_call';
```

SQLite enforces foreign keys only when `PRAGMA foreign_keys = ON` is set on the
connection. The connection settings are in [`concurrency.md`](concurrency.md).

## `sessions`

One row per session. Provider, session id and directory are plain columns, so filtering by
any of them needs no JSON or path parsing.

| Column | Content |
|---|---|
| `id` | internal key; `session_id` in the other tables refers to it. It differs between databases, so the CLI does not accept it. |
| `provider` | `claude`, `codex` or `pi` |
| `external_id` | the session id the harness uses; `--session-id` on the command line |
| `cwd` | the directory the session started in, as the harness wrote it |
| `parent_external_id` | `external_id` of the parent session, for subagents and forks. Not a foreign key: the parent may not be stored. |
| `title`, `model` | last known values |
| `started_at`, `updated_at` | first and last record timestamps, in UTC as `YYYY-MM-DDTHH:MM:SS.sssZ`, so they compare as text |
| `source_path` | the transcript file |

## `records`

Every complete transcript line, unmodified, by 1-based line number. A line is stored even
when no event is derived from it, so an unknown record type loses nothing.
This includes the large Claude `api-request*` records, which hold the system prompt and tool
definitions.

Raw lines are stored once. Events point at their line instead of copying it.

## `events`

The normalized timeline. One line can produce several events; `block_no` orders them.

| Column | Content |
|---|---|
| `kind` | see below |
| `text` | see below |
| `role` | the role in the transcript, such as `user` or `assistant` |
| `usage_json` | token usage as the harness reports it. The fields differ per harness. |
| `native_id`, `native_parent_id` | the harness's own record id and its parent, needed to follow branches |
| `tool_call_id` | links a `tool_result` to its `tool_call` |
| `is_error` | 1 or 0 on a `tool_result`; `NULL` when the harness does not say |

| `kind` | `text` holds |
|---|---|
| `message` | the text blocks |
| `tool_call` | the arguments, as JSON |
| `tool_result` | the output |
| `checkpoint` | the compaction or branch summary |

## `tool_calls`

A view with one row per call, joined to its result. A call without a result has not
finished or was interrupted.

## Example queries

Sessions of one provider in one directory:

```sql
SELECT external_id, title, updated_at
FROM sessions
WHERE provider = 'claude' AND cwd = '<path-to-project>'
ORDER BY updated_at DESC;
```

Tools that fail most, per provider and directory:

```sql
SELECT s.provider, s.cwd, t.tool_name, COUNT(*) AS failures
FROM tool_calls t
JOIN sessions s ON s.id = t.session_id
WHERE t.is_error = 1
GROUP BY s.provider, s.cwd, t.tool_name
ORDER BY failures DESC;
```

### Images

Claude Code writes the images that a tool returns into the transcript as base64, so they are in
`records`. The event has only a placeholder such as `[image: image/png]`. Session id, `line_no`
and `block_no` identify it; `session show --json` prints all three. This query returns the images
of a session with the path that was read:

```sql
SELECT e.line_no, e.block_no,
       json_extract(c.text, '$.file_path') AS file_path,
       json_extract(r.raw, b.fullkey || '.source.data') AS base64
FROM sessions s
JOIN events e ON e.session_id = s.id AND e.kind = 'tool_result'
JOIN events c ON c.session_id = s.id AND c.kind = 'tool_call'
             AND c.tool_call_id = e.tool_call_id
JOIN records r ON r.session_id = s.id AND r.line_no = e.line_no
JOIN json_each(r.raw, '$.message.content[' || (e.block_no - 1) || '].content') b
WHERE s.provider = 'claude' AND s.external_id = '<session-id>'
  AND json_extract(r.raw, b.fullkey || '.type') = 'image'
ORDER BY e.line_no, e.block_no, b.key;
```

Add `AND e.line_no = <n> AND e.block_no = <n>` to get one image, and decode `base64` to get the
file.

## Retention

A session outlives its transcript. Nothing is deleted when the source file disappears,
only by [`archive delete`](cli.md#archive-delete). The database therefore keeps prompts,
source code, command output and any leaked secrets for longer than Claude Code would. It
is created readable by the user only, where the platform supports file modes.
