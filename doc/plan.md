# Implementation plan

Each step is one small, reviewable change that leaves the program working. Commands that
are not built yet say so and exit with 1.

| # | Step | Depends on |
|---|---|---|
| 1 | [Empty app](#1-empty-app) | - |
| 2 | [Command line surface](#2-command-line-surface) | 1 |
| 3 | [Database location](#3-database-location) | 2 |
| 4 | [Database and schema](#4-database-and-schema) | 3 |
| 5 | [Storing a session](#5-storing-a-session) | 4 |
| 6 | [Claude Code normalizer](#6-claude-code-normalizer) | 5 |
| 7 | [`ingest`](#7-ingest) | 6 |
| 8 | [`list`](#8-list) | 7 |
| 9 | [`show`](#9-show) | 7 |
| 10 | [Codex normalizer](#10-codex-normalizer) | 7 |
| 11 | [Pi normalizer](#11-pi-normalizer) | 7 |
| 12 | [`hook`](#12-hook) | 6, 10, 11 |
| 13 | [`hook-config`](#13-hook-config) | 12 |
| 14 | [`stats sessions`](#14-stats-sessions) | 7 |
| 15 | [`stats db`](#15-stats-db) | 7 |
| 16 | [`archive export`](#16-archive-export) | 7 |
| 17 | [`archive delete`](#17-archive-delete) | 7 |
| 18 | [Acceptance in real sessions](#18-acceptance-in-real-sessions) | 13 |

After step 7 the tool is already useful: it can save existing Claude Code sessions before
the harness deletes them. Reports are designed after step 18, once there is data to query.

## Rules for every step

A step is done when all of these pass:

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- **One commit per step**, made when the checks above pass. The message is a one-line topic,
  a blank line, and a short paragraph with the details. It has no attribution trailers.
- **Unit tests** sit next to the code and cover its logic. They use an in-memory or
  temporary database, never the user's.
- **Command tests** in `tests/` run the built binary and check stdout, stderr and the exit
  code. They set `--db` to a temporary file and the home directory to a temporary one.
- **Fixtures** in `tests/fixtures/<provider>/` are small and written by hand. Real
  transcripts are never committed: they can contain secrets.
- **The current time is a parameter** of the functions that need it, so tests use fixed dates.
- **Local corpus checks** are run by hand against a temporary database. They print counts
  only.

## Layout

```
Cargo.toml
src/main.rs            entry point, exit codes
src/cli.rs             command line definition
src/config.rs          database location
src/schema.sql         tables, index and view
src/store.rs           connection, schema creation, storing and reading sessions
src/normalize/mod.rs   normalized types, shared helpers
src/normalize/claude.rs, codex.rs, pi.rs
src/commands/          one file per command
tests/                 command tests and fixtures
```

Dependencies: `clap`, `serde`, `serde_json`, `toml`, `rusqlite` with bundled SQLite, and
`tempfile` for tests. An addition needs a reason.

## Foundations

### 1. Empty app

Build: the `ai-session-persister` crate with a `main` that does nothing, and a
`.gitignore` for `target/`. `Cargo.toml` has `license = "Apache-2.0"` and
`authors = ["Yury Antonov"]`.

Tests: one command test that runs the binary and expects exit code 0.

### 2. Command line surface

Build: every command, subcommand and option from [`cli.md`](cli.md), with help texts. Each
command prints "not implemented" to stderr and exits with 1.

Tests:

- every documented command line parses
- a missing `--provider` on `hook`, `ingest` and `hook-config` is rejected, and so is an
  unknown provider
- argument errors exit with 1, never 2; `--help` and `--version` exit with 0

### 3. Database location

Build: `--db`, then `config.toml`, then the default.

Tests:

- each source, and each one overriding the next
- a missing config file is fine; a malformed one, an unknown key and a relative `db` path
  are errors that name the file

### 4. Database and schema

Build: open or create the database and its directory, set the pragmas in the documented
order, create the schema when `user_version` is 0. This also proves that bundled SQLite
compiles on Windows.

Tests:

- a new database has all tables, the index, the view and `user_version` 1
- opening twice changes nothing; a newer `user_version` is an error
- `src/schema.sql` is the same as the definition in [`schema.md`](schema.md)
- deleting a session deletes its records and events

### 5. Storing a session

Build: the normalized session type, and the capture transaction from
[`concurrency.md`](concurrency.md). Reading the transcript is a function passed to it, so
that it runs after the lock is taken.

Tests:

- storing twice leaves identical rows and the same `sessions.id`
- a longer transcript replaces the shorter one
- an error while reading leaves the previous capture unchanged
- the same `external_id` under two providers gives two sessions
- the `tool_calls` view pairs calls with results and shows a call without a result

## Importing and reading

### 6. Claude Code normalizer

Build: transcript lines to a normalized session, by the rules in
[`normalization.md`](normalization.md). The helpers that all harnesses share are written
here: reading complete lines, joining text blocks, the first-message title.

Tests:

- messages, tool calls, tool results and errors
- each Claude Code trap: subagent identity, repeated usage, `api-request-blob`
- each title source, including a first message with several lines and one over 80 characters
  with non-ASCII text
- an unknown record type and an invalid JSON line give a record and no event
- an unterminated last line is skipped

### 7. `ingest`

Build: files and directories, searched recursively for `*.jsonl`, with one transaction per
file. Codex and Pi stay "not implemented".

Tests:

- a file, a directory with subdirectories, and several paths
- running twice leaves identical rows
- a file that fails is reported, the others are stored, and the exit code is 1

Corpus check: every complete line of the local Claude Code transcripts has a record, and
every tool result links to a call.

### 8. `list`

Build: metadata of stored sessions, newest first.

Tests:

- order by last activity, with sessions without `updated_at` last
- `--provider`, `--limit`, and the default limit of 50
- full ids are printed, messages and tool calls are not
- an empty database gives an empty list and exit code 0

### 9. `show`

Build: the lookup by id, the readable timeline, and `--json`.

Tests:

- an exact id wins over a prefix; a unique prefix works
- several matches are listed with their providers, and exit with 1
- `--provider` selects one of two equal ids; an unknown id exits with 1
- long tool output is shortened in the timeline and complete in `--json`

### 10. Codex normalizer

Build: the Codex rules, including titles from `session_index.jsonl`, and
`ingest --provider codex`.

Tests:

- messages, both kinds of tool call and their results
- each Codex trap: subagent identity, `event_msg` copies, missing item ids
- model from `turn_context`, usage from `token_count`
- title from the index, with the last line winning; from the first `UserMessage`; and with a
  missing index

Corpus check: every tool result links to a call.

### 11. Pi normalizer

Build: the Pi rules, including the parent lookup, and `ingest --provider pi`.

Tests:

- messages, tool calls, and tool results whose id is on the message
- `compaction` and `branch_summary` become checkpoints; branches keep their parent ids
- parent found in the database, found in the file, and not found
- title from the last `session_info`, and from the first message

Corpus check: every tool result links to a call, or the exception is explained.

## Capturing

### 12. `hook`

Build: read the payload, choose the transcript path, store the session.

Tests:

- a stored session prints `{}` and exits with 0
- a missing or `null` path stores nothing, prints `{}` and exits with 0
- `SubagentStop` stores the subagent and leaves the parent unchanged; with a `null`
  `agent_transcript_path` it stores nothing
- identity comes from the transcript when the payload `session_id` differs
- invalid JSON, an unreadable transcript, a locked database and bad arguments exit with 1,
  never 2, and print nothing to stdout
- 16 parallel processes on one new database leave one session with the right rows

Measurement: the time to store the largest local transcript, in a release build. It must
stay well below the 3 seconds that Codex allows at session end.

### 13. `hook-config`

Build: the output for each provider, as in [`cli.md`](cli.md).

Tests:

- the Claude Code and Codex snippets are valid JSON with all documented events and timeouts
- `--db` appears only when it was passed, and a path with spaces survives
- each output names the target file and says to append to existing hooks; Codex mentions
  `/hooks`
- the Pi extension uses the documented events and package name

## Statistics and archive

### 14. `stats sessions`

Build: counts per period and provider.

Tests:

- all six periods on fixed dates, including an ISO week that crosses a year
- the default is `month`; periods without sessions are left out
- sessions without `started_at` are in `unknown`; totals match the `sessions` table

### 15. `stats db`

Build: rows and size per table, file size, free space, WAL size.

Tests:

- all three tables are listed with the right row counts
- table sizes, with their indexes, are above zero and not larger than the file
- a database without a WAL file works

### 16. `archive export`

Build: parsing `<age>`, the cutoff, and the copy to a new database.

Tests:

- every unit; `0d`, `5x`, `d`, `-1d` and `1.5m` are rejected
- one month before 31 March, and one year before 29 February
- a session exactly at the cutoff is kept out; one without `updated_at` is never selected
- the export opens with `list` and `show`, and has the same records and events
- an existing output file is an error and is not changed; the source is not changed

### 17. `archive delete`

Build: the summary, the question, the deletion and the compaction. The answer and the
terminal check are passed in, so tests can supply them.

Tests:

- only `yes` deletes; `no`, `y`, an empty answer and end of input delete nothing
- stdin that is not a terminal deletes nothing and exits with 1
- no match means no question
- a session updated while the question is open is kept
- after `yes`, the deleted text is in neither the database file nor the WAL file

## Acceptance

### 18. Acceptance in real sessions

By hand, on Windows, with a temporary `--db`: configure each harness from the
`hook-config` output, then check with `list` and `show`:

- one session with a tool call, for each harness
- one resumed session, which stays one session with the new messages added
- one subagent in Claude Code and one in Codex, stored with its parent id
- the binary is found by name, without a path or extension

Then remove the test configuration, or switch it to the default database.
