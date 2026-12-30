# Documentation

`ai-session-persister` is a Rust command line tool. Harness hooks call it to copy Claude
Code, Codex and Pi sessions into one normalized SQLite database, which can then be queried
instead of three transcript formats.

| Document | Content |
|---|---|
| [`cli.md`](cli.md) | CLI reference: commands, database location, exit codes, hook configuration per harness |
| [`schema.md`](schema.md) | SQLite schema, column meanings, example queries |
| [`concurrency.md`](concurrency.md) | how parallel hooks share one database, and what a capture can miss |
| [`normalization.md`](normalization.md) | how each harness maps to the schema, and the traps |
| [`session-default-layout.md`](session-default-layout.md) | where each harness stores transcripts, and their record shapes |

## Scope

In scope:

- one native binary, with no daemon and no runtime to install
- capture through lifecycle hooks, plus an explicit import for existing transcripts
- messages, tool calls, tool results, compaction checkpoints, models and token usage
- the original transcript lines, unmodified
- statistics about the stored sessions and the database size
- export and deletion of old sessions from the database, on request

Out of scope:

- analyzing what the sessions contain: other tools can query the database
- editing harness configuration: the tool prints it, the user applies it
- modifying or deleting transcripts
- watching the filesystem
- resuming sessions or replaying tool calls
