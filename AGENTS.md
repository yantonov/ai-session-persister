# AGENTS.md

## Project
`session-analyzer` mines coding agent sessions for evidence about which harness
guidance works. Its first layer is the command line tool `ai-session-persister`:
hooks of Claude Code, Codex and Pi call it to store each session in one normalized
SQLite database. The second layer, reports on that database, is not designed yet.

Stack: Rust (edition 2024), plain `cargo`, one crate. SQLite is compiled in through
`rusqlite`. No server, no daemon, no network calls.

## Commands
- Setup: `cargo build`
- Run: `cargo run -- --db target/dev.sqlite3 <command>`. Without `--db` it uses the
  user's own database.
- Tests: `make test`
- Lint: `make lint`; format: `cargo fmt`
- Install: `make install` copies a release build to `~/.local/bin`. It is not part of
  `check`, so verification never writes outside `target/` and temporary directories.
- **Full verification: `make check`**

## Validation
- `make check` runs the format check, clippy with warnings as errors, and all tests.
- One area: `cargo test normalize::codex`. One command test file: `cargo test --test hook`.
- After a change to a normalizer, also import real transcripts into a temporary `--db`.
  Print counts only, never content.

## Hard constraints (MUST / MUST NOT)
1. MUST NOT: exit with code 2. Claude Code and Codex read 2 from a hook as "keep
   working", so a failure would push the agent into more work.
2. MUST NOT: commit real transcripts. They can contain secrets, so fixtures in
   `tests/fixtures/` are written by hand.
3. MUST NOT: write to harness files or transcripts. `hook-config` only prints; the user
   applies it.
4. MUST: read the transcript inside the capture transaction. Read earlier, an older copy
   can overwrite a newer one.
5. MUST: take the session identity from the transcript, not from the hook payload. The
   payload of a subagent names its parent.
6. MUST: keep every transcript line in `records`, also when no event comes from it. The
   harness deletes its own copy.
7. MUST: change `doc/schema.md` and `src/schema.sql` together. A test compares them.
8. MUST NOT: add a crate without a stated reason.

## Work rules
- Commit messages: a one-line topic, a blank line, then a short paragraph with the
  details. No attribution trailers.
- Update the document in `doc/` that describes the behaviour in the same commit.

## Details (read when needed)
- `doc/index.md`: scope and all documents
- `doc/cli.md`: before changing a command, an exit code or the hook configuration
- `doc/schema.md`: before changing tables or writing queries
- `doc/concurrency.md`: before changing how sessions are stored or deleted
- `doc/normalization.md`: before changing how a transcript becomes events
- `doc/session-default-layout.md`: for the transcript formats of the harnesses
