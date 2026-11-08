# session-analyzer

Analyze Claude Code, Pi, and Codex session transcripts automatically, and turn what
they contain into concrete improvements to local harness configuration, agent
documentation, and prompt assets.

## Table of contents

- [Why](#why)
- [What it does](#what-it-does)
  - [Inputs](#inputs)
  - [Outputs](#outputs)
- [Documentation](#documentation)
- [Status](#status)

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
Codex together hold several hundred sessions and well over 250 MB of transcripts. The
work is analysis, not collection.

## What it does

`session-analyzer` reads the local session stores of each harness, normalizes them into
one record model, and reports on patterns that map back to harness and documentation
changes.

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

Exact report formats are not fixed yet. The session formats are documented in
[`doc/session-default-layout.md`](doc/session-default-layout.md), and the current
design lives in [`doc/spec.md`](doc/spec.md).

## Documentation

- [`doc/session-default-layout.md`](doc/session-default-layout.md) - where each harness
  stores sessions, the on-disk layout, the record shapes, and the differences that
  matter when reading them.
- [`doc/spec.md`](doc/spec.md) - the project specification. Not written yet.

## Status

Early. The storage research is done and documented. The record model, the normalizers
and the reports are not built.
