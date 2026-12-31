# ai-session-persister

Store Claude Code, Codex and Pi sessions in one normalized SQLite database, so they outlive
the transcripts of the harness and can be read and queried in one format.

## Table of contents

- [Why](#why)
- [What it does](#what-it-does)
  - [Commands](#commands)
  - [Setup](#setup)
  - [Inputs](#inputs)
  - [Output](#output)
- [Documentation](#documentation)
- [Development](#development)
- [Status](#status)
- [License](#license)

## Why

Each harness stores its sessions locally as JSONL transcripts: the prompts, the answers, the
tool calls and their results. That is not a lasting or convenient archive:

- **Transcripts disappear.** Claude Code deletes them after about a month.
- **Every harness has its own format.** The files share no schema, so one question about all
  sessions needs three parsers.
- **Files are hard to query.** Finding a session, or counting sessions per month, means
  scanning all of them.

This tool copies the sessions into one database that you own. It keeps every original
transcript line next to the normalized data, so nothing is lost in the conversion.

## What it does

`ai-session-persister` is one native binary. Each harness calls it from its own lifecycle
hooks, so sessions are stored as they happen, without a daemon. Existing transcripts can be
imported. Stored sessions can be listed, printed, counted, exported and deleted.

It does not analyze what the sessions contain. Other tools can do that with SQL on the
database.

### Commands

```
ai-session-persister hook --provider <name>              # called by the harness
ai-session-persister ingest --provider <name> <path>...  # import existing transcripts
ai-session-persister config current                      # print the current config.toml
ai-session-persister config location                     # print where config.toml belongs
ai-session-persister config hook --provider <name>       # print the hook configuration
ai-session-persister session list [--provider <name>] [--limit <n>]  # newest first
ai-session-persister session show --session-id <id>     # print one session
ai-session-persister session files --session-id <id> [--output <dir>]  # list or save images
ai-session-persister stats sessions [--per <period>]    # count sessions per period
ai-session-persister stats db                           # row counts and table sizes
ai-session-persister archive export --older-than <age> --output <file>
ai-session-persister archive delete --older-than <age>  # asks for confirmation
ai-session-persister version                            # version and commit of the binary
```

`<name>` is `claude`, `codex` or `pi`, in any case, or a unique short form such as `cl`.
`config` only prints to stdout; it never edits
configuration files. The database is `~/.ai-session-persister/sessions.sqlite3` unless
`~/.ai-session-persister/config.toml` or `--db` says otherwise.

### Setup

Build the tool, import what exists, and configure each harness from the output of
`config hook`. `make install` copies the binary to `~/.local/bin`:

```
make install
ai-session-persister ingest --provider claude "$HOME/.claude/projects"
ai-session-persister ingest --provider codex "$HOME/.codex/sessions"
ai-session-persister ingest --provider pi "$HOME/.pi/agent/sessions"
ai-session-persister config hook --provider claude
```

### Inputs

| Harness | Default location |
|---|---|
| Claude Code | `~/.claude/projects/<encoded-cwd>/*.jsonl` |
| Pi | `~/.pi/agent/sessions/--<encoded-cwd>--/*.jsonl` |
| Codex | `~/.codex/sessions/<yyyy>/<mm>/<dd>/rollout-*.jsonl` |

The formats differ. Claude Code stores flat records linked by `uuid`/`parentUuid`, Pi
stores a versioned entry tree linked by `id`/`parentId`, and Codex stores timestamped
rollout events with a session metadata header. Each harness therefore gets its own
normalizer; there is no shared parser.

### Output

One SQLite database: sessions, their events (messages, tool calls, tool results and
compaction checkpoints), and the original transcript lines. [`doc/schema.md`](doc/schema.md)
describes the tables and has example queries.

## Documentation

- [`doc/session-default-layout.md`](doc/session-default-layout.md) - where each harness
  stores sessions, the on-disk layout, the record shapes, and the differences that
  matter when reading them.
- [`doc/index.md`](doc/index.md) - start here: scope, and a list of all documents.
- [`doc/cli.md`](doc/cli.md) - commands, exit codes and hook configuration.
- [`doc/schema.md`](doc/schema.md) - the SQLite schema.
- [`doc/concurrency.md`](doc/concurrency.md) - how parallel hooks share one database.
- [`doc/normalization.md`](doc/normalization.md) - how each harness maps to the schema.

## Development

`make check` has to pass before each commit. It checks formatting, runs clippy and runs all
tests. GitHub Actions runs it on Linux and Windows for every push to `master` and every pull
request. `make help` lists the other targets, and [`AGENTS.md`](AGENTS.md) has the rules for
changes.

Test transcripts in `tests/fixtures/` are written by hand. Never commit real ones: they can
contain secrets.

## Status

All commands are built and tested. Capture through hooks was checked
in real Claude Code and Pi sessions on Windows.

## License

Apache License 2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
