# session-analyzer

Analyze Claude Code, Pi, and Codex session transcripts automatically, and turn what
they contain into concrete improvements to local harness configuration, agent
documentation, and prompt assets.

## Table of contents

- [Why](#why)
- [What it does](#what-it-does)
  - [Capture](#capture)
  - [Inputs](#inputs)
  - [Outputs](#outputs)
- [Documentation](#documentation)
- [Development](#development)
- [Status](#status)
- [License](#license)

## Why

Harness configuration is written once and then trusted forever. An `AGENTS.md` rule, a
skill description, a system prompt section, or a tool description is added because it
seemed useful, and afterwards nobody can prove that it helps, that it is ever read, or
that it prevents the mistakes it was written for.

The evidence needed to answer those questions already exists. Every session, on every
one of these harnesses, is stored locally as a JSONL transcript: the prompts that were
sent, the rules that were loaded, the tools that were called, the corrections the user
made, and the tangents the agent took before it got the task right.

Read as a whole, those transcripts show which guidance is doing work and which is
inert. This project mines them for that evidence, so harness changes stop being
guesses and start being measurements:

- **Rules that are ignored.** A convention is stated in `AGENTS.md` and the agent
  breaks it in a later session. The transcript shows both, so the rule can be rewritten
  or moved to a place the agent actually reads.
- **Rework loops.** The same misunderstanding, the same wrong file, the same failed
  command, repeated across projects, points at a missing instruction or a misleading
  description rather than at the individual task.
- **Documentation gaps.** Questions the user asks in the first turn of a session are
  documentation requests by another name: the material existed but was not findable.
- **Dead weight.** Guidance that is never referenced, never contradicted and never
  followed up on is a candidate for removal. Context is a budget; unused rules spend it.
- **Cost and duration.** Token, tool-call and wall-clock patterns per project and per
  model make the price of a harness change comparable.

The corpus is large and already available: on this machine alone, Claude Code, Pi and
Codex together hold more than a thousand sessions and over 400 MB of transcripts. It is
not permanent, though: Claude Code deletes transcripts after about a month, so sessions
have to be copied out before patterns can be followed over time.

## What it does

The project has two layers. Capture is a Rust command line tool, `ai-session-persister`,
that copies the sessions of each harness into one normalized SQLite database. Analysis
reads that database and reports on patterns that map back to harness and documentation
changes.

### Capture

Each harness calls the tool from its own lifecycle hooks, so sessions are stored as they
happen, without a daemon. Existing transcripts can be imported.

```
ai-session-persister hook --provider <name>              # called by the harness
ai-session-persister ingest --provider <name> <path>...  # import existing transcripts
ai-session-persister config current                      # print the current config.toml
ai-session-persister config hook --provider <name>       # print the hook configuration
ai-session-persister session list [--provider <name>] [--limit <n>]  # newest first
ai-session-persister session show --session-id <id>     # print one session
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

To set it up, build it, import what exists, and configure each harness from the output of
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

### Outputs

Reports about guidance and harness behavior: rules that are stated but violated,
repeated failure patterns, first-turn questions that reveal documentation gaps, unused
configuration, and per-project token and duration profiles.

Exact report formats are not fixed yet.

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
tests. `make help` lists the other targets, and [`AGENTS.md`](AGENTS.md) has the rules for
changes.

Test transcripts in `tests/fixtures/` are written by hand. Never commit real ones: they can
contain secrets.

## Status

The capture tool works: all commands are built and tested. Capture through hooks was checked
in real Claude Code and Pi sessions on Windows. The same check in Codex is still to be done.
Reports are not designed yet.

## License

Apache License 2.0. See [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
