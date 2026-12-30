# Documentation

`ai-session-persister` is the Rust command line tool of this project. Harness hooks call
it to copy Claude Code, Codex and Pi sessions into one normalized SQLite database.
Analysis then runs on that database instead of on three transcript formats.

These documents cover the capture layer. Reports are a later layer and are not designed
yet.

| Document | Content |
|---|---|
| [`cli.md`](cli.md) | CLI reference: commands, database location, exit codes, hook configuration per harness |
| [`schema.md`](schema.md) | SQLite schema, column meanings, example queries |
| [`concurrency.md`](concurrency.md) | how parallel hooks share one database, and what a capture can miss |
| [`normalization.md`](normalization.md) | how each harness maps to the schema, and the traps |
| [`session-default-layout.md`](session-default-layout.md) | where each harness stores transcripts, and their record shapes |
| [`plan.md`](plan.md) | implementation steps |

## Scope

In scope:

- one native binary, with no daemon and no runtime to install
- capture through lifecycle hooks, plus an explicit import for existing transcripts
- messages, tool calls, tool results, compaction checkpoints, models and token usage
- the original transcript lines, unmodified
- statistics about the stored sessions and the database size
- export and deletion of old sessions from the database, on request

Out of scope:

- editing harness configuration: the tool prints it, the user applies it
- modifying or deleting transcripts
- watching the filesystem
- resuming sessions or replaying tool calls
