# CLI reference

## Commands

```
ai-session-persister [--db <path>] <command>

  hook --provider <name>                  read a hook payload on stdin, store the session
  ingest --provider <name> <path>...      import files, or directories recursively
  config current                          print the current config.toml to stdout
  config location                         print the path where config.toml belongs
  config hook --provider <name>           print the hook configuration to stdout
  session list [--provider <name>] [--limit <n>]
                                          list stored sessions, newest first; all providers by default
  session show --session-id <id> [--provider <name>] [--json]
                                          print one stored session
  session files --session-id <id> [--provider <name>] [--output <dir>]
                                          list images and documents in a session, or save them
  stats sessions [--per <period>]         count stored sessions per period and provider
  stats db                                print row counts and sizes of all tables
  archive export --older-than <age> --output <file>
                                          copy old sessions to a separate database
  archive delete --older-than <age>       delete old sessions, after confirmation
  version                                 print the version and the commit of this binary
```

`<name>` is `claude`, `codex` or `pi`. `--provider` is required for `hook`,
`ingest` and `config hook`: every caller knows it, and guessing it from file contents is
fragile. In the `session` commands it is an optional filter. `stats` and
`archive` cover all providers.

A provider can be shortened to any letters that occur in its name in the same order, if they fit
only one provider: `cl` is `claude`, `cx` is `codex`, `p` is `pi`. Case is ignored. `c` fits both
`claude` and `codex`, so it is an error that lists them. Use full names in hook configuration
and scripts: a short form can become ambiguous when a provider is added.

`version`, `--version` and `-V` print the same line, `ai-session-persister <version> (<hash>)`.
The hash is the full commit hash at build time, or `unknown` for a build without git.
Uncommitted changes are not marked.

`session list` orders sessions by last activity, `updated_at`, newest first; sessions without it come
last. `--limit` defaults to 50. It prints metadata only, never messages or tool calls: the
provider, full session id, last activity, directory and title. To read a session, pass its
id to `session show`.

`session show` matches `--session-id` against `external_id`: an exact match first, then a unique
prefix. Pi accepts custom session ids, so one id can exist under two providers. When several
sessions match, `session show` prints them with their providers and exits with 1; it never guesses.
The default output is a readable timeline with long tool output shortened. `--json` prints
all session metadata and normalized events without truncation. It excludes raw transcript records.

`session files` lists the images and documents that the messages of a session contain, and with
`--output` also saves them to that directory. It finds the session like `session show`:

```
FILE              TYPE       BYTES  SOURCE
120-1-screen.png  image/png  48213  /work/screen.png
```

- The name is the transcript line, the number of the file in that line, and the name of the file
  that the tool read, if there was one. The line is `line_no` in the [schema](schema.md), and in
  `session show --json`. The extension follows the type.
- Only files whose content is in the transcript are found, not links to them. Text that a tool
  read or wrote is in `session show`.
- A file that cannot be decoded is reported and the rest are still listed and saved; the exit
  code is then 1.
- Saving again is harmless. If another file has the same name, it is kept and the command exits
  with 1.

`ingest` fills the database with sessions that predate the hooks, and repairs gaps left
by hooks that failed. Directories are searched for `*.jsonl`. If a file fails to import or the
type of a directory entry cannot be determined, `ingest` reports the path and error,
continues with the remaining entries and exits with 1. Running it again is safe, also
with older copies of the transcripts: they do not replace newer ones.

`hook` and `ingest` create the database on first use. All other commands that read it exit with 1
when it does not exist, so a mistyped path is not mistaken for an empty database. New databases and archives use SQLite
application ID `0x41495350` (`AISP`). Every command rejects a nonempty database with a
missing or different ID before switching to WAL, even if its table names match.

For an older database or archive, first confirm that it belongs to ai-session-persister
and that `PRAGMA application_id;` returns zero. Set the ID once with
`PRAGMA application_id = 0x41495350;` in SQLite. This leaves the schema version unchanged.

## Statistics

Both subcommands only read the database.

### `stats sessions`

`<period>` is `day`, `week`, `month`, `quarter`, `half-year` or `year`. The default is
`month`. One row per period, newest first, and one column per provider:

```
period    claude  codex    pi  total
2026-Q4       26     31   412    469
2026-Q3        0     12   180    192
total         26     43   592    661
```

| Period | Label |
|---|---|
| `day` | `2026-12-30` |
| `week` | `2026-W53`, the ISO week, which starts on Monday |
| `month` | `2026-12` |
| `quarter` | `2026-Q4` |
| `half-year` | `2026-H2` |
| `year` | `2026` |

- A session counts once, in the period of its `started_at`, in UTC.
- Subagent sessions are counted, as in `session list`.
- Periods without sessions are left out. Sessions without `started_at` are in a last row,
  `unknown`.

### `stats db`

```
table       rows      size
sessions     661    0.2 MB
records   412034  398.1 MB
events    288120  121.7 MB

database file   524.3 MB, of which 4.3 MB free
WAL file          1.1 MB
```

A table's size includes its indexes. It comes from the SQLite `dbstat` virtual table, which
the bundled SQLite of `rusqlite` enables. Free space is what `VACUUM` would release.

## Archive

`<age>` is a whole number of at least 1 and a unit:

| Unit | Meaning | Example |
|---|---|---|
| `h` | hours | `12h` |
| `d` | days | `30d` |
| `m` | calendar months, not minutes | `6m` |
| `y` | calendar years | `1y` |

A session is older than `<age>` when its last activity, `updated_at`, is before now minus
`<age>`, in UTC. A session without `updated_at` is never selected. Months and years round
down to a valid date: one month before 31 March is the last day of February.

### `archive export`

Copies the selected sessions, with their records and events, to a new SQLite database with
the same [schema](schema.md). The other commands can read it:

```
ai-session-persister archive export --older-than 6m --output old-sessions.sqlite3
ai-session-persister --db old-sessions.sqlite3 session list
```

Export prints the path it used. If the requested file already exists, export keeps it and
adds a random suffix before the extension, for example
`old-sessions-6d3e2b54b1ae4e45ac78467a71cbd9ef.sqlite3`. Concurrent exports reserve their
files atomically. Export deletes no sessions and creates no file when no session is old enough.

### `archive delete`

The command shows how many sessions currently match the cutoff and asks for confirmation.

```
Database: ~/.ai-session-persister/sessions.sqlite3
Sessions with no activity since 2026-06-30T10:00:00Z: 42
  claude 12, codex 20, pi 10
To keep a copy, answer no and run archive export first.
Delete them permanently? (yes/no):
```

- Only the full word `yes` deletes. Any other answer deletes nothing and exits with 0.
- When stdin is not a terminal, it deletes nothing and exits with 1. There is no flag to
  skip the question.
- When nothing matches, it says so and does not ask.
- It does not require an earlier export. The output suggests one.
- Transcripts are not touched. If one still exists, a later hook or `ingest` stores the
  session again.

**The cutoff stays fixed, but the count can change.** After `yes`, the command deletes all
sessions whose stored `updated_at` is then earlier than the displayed cutoff. For example,
while the prompt is open, `ingest` can add an old session that will be deleted, and a hook
can record new activity that will spare a session included in the initial count. The command
reports how many sessions it actually deleted.

After deleting, it compacts the database before printing the final count. Without
compaction, deleted text stays readable in the file. If compaction fails, the command says so and exits with 1; the sessions are already
deleted.

## Database location

First match wins:

1. `--db <path>`
2. `db` in `~/.ai-session-persister/config.toml`
3. `~/.ai-session-persister/sessions.sqlite3`

```toml
db = "<path-to>/sessions.sqlite3"
```

The file is optional and `db` is its only key. The path must be absolute, because hooks
run in the working directory of whichever session triggered them. A malformed file is an
error: falling back silently would split the data over two databases.

`config current` prints the location in use as the content of a `config.toml`. When the file
does not exist or does not set `db`, that is the default location; `--db` overrides both. It
creates neither the file nor the database, and does not repeat comments from an existing file.

`config location` prints the absolute path of `config.toml`, whether or not the file exists, so
you know where to create it. It does not read or create the file, and `--db` does not change it.

The home directory layout is the same on every platform and matches `~/.claude`,
`~/.codex` and `~/.pi`.

The database must be on a local disk; see [`concurrency.md`](concurrency.md).

## Hook behaviour

`hook` reads one JSON object from stdin, takes the transcript path from it, and stores
that transcript.

On `SubagentStop`, Claude Code and Codex send two paths: `transcript_path` is the parent and
`agent_transcript_path` is the subagent. The hook then uses only `agent_transcript_path`. The
payload `session_id` is the parent's, which is one reason why identity comes from the
transcript.

| Situation | Exit code | stdout | stderr |
|---|---|---|---|
| Stored | 0 | `{}` | - |
| No transcript path, or it is `null` | 0 | `{}` | - |
| Any failure, including bad arguments, a payload that is not a JSON object, or a path that is not a string | 1 | - | the reason |

**`hook` must never exit with 2.** On `Stop` and `SubagentStop`, Claude Code and Codex read exit
code 2 as "do not stop, continue with this reason", so a storage failure would push the
agent into more work. `clap` exits with 2 on a usage error by default, so argument errors
need an explicit mapping to 1.

`{}` is printed because Codex rejects plain text on stdout from these two hooks.

How parallel hooks share the database is in [`concurrency.md`](concurrency.md).

## Hook configuration per harness

`config hook` prints the target file and any manual step, then an empty line and the snippet. It never reads or
writes harness files.

In the examples below, `<path-prefix-if-binary-is-not-in-path>` is empty when the binary is on
the `PATH` that the harness sees, which can be shorter than the one in an interactive shell.
Otherwise it is the absolute directory of the binary, with a trailing `/`. `config hook`
prints the bare binary name, so that its output works when pasted unchanged, and a note on
when to add the prefix.

It includes `--db` only when `--db` was passed to `config hook`. Otherwise the hook
resolves the location at run time, so changing `config.toml` moves all three harnesses
without touching their configuration.

The output must tell the user to append to existing hook arrays, not replace them.

### Claude Code

Target: `~/.claude/settings.json`. Events: `Stop`, `SubagentStop`, `SessionEnd`. All three
use the same handler; `Stop` is shown:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "<path-prefix-if-binary-is-not-in-path>ai-session-persister",
            "args": ["hook", "--provider", "claude"],
            "timeout": 30
          }
        ]
      }
    ]
  }
}
```

- `args` selects the exec form, which starts the binary without a shell, so a prefix with
  spaces needs no quoting.
- `SessionEnd` hooks get 1.5 seconds by default; an explicit `timeout` raises that, up to
  60 seconds.

### Codex

Target: `~/.codex/hooks.json`. Events: `Stop`, `SubagentStop`, `SessionEnd`. `Stop` is
shown:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "<path-prefix-if-binary-is-not-in-path>ai-session-persister hook --provider codex",
            "timeout": 30
          }
        ]
      }
    ]
  }
}
```

- `SessionEnd` allows at most 3 seconds, so its `timeout` is 3 and `Stop` is the primary
  capture point.
- `SessionEnd` does not run for subagents, so they are captured on `SubagentStop`.
- `command` is one command line, so a prefixed path that contains spaces must be quoted.
- `commandWindows` overrides `command` on Windows, if a different command is needed there.
- New hooks do not run until the user trusts them with `/hooks`. The output must say so.

### Pi

Target: `~/.pi/agent/extensions/ai-session-persister.ts`. Pi uses TypeScript extensions for
lifecycle events, so `config hook --provider pi` prints an extension that starts the
binary and writes `{"transcript_path": "..."}` to its stdin.

- Events: `agent_settled` and `session_shutdown`. `agent_end` also fires before retries
  and queued messages, so it is not an end-of-work signal.
- The path comes from `ctx.sessionManager.getSessionFile()`. It is undefined for
  `--no-session` runs, which are skipped.
- A capture failure must not reject the handler. Pi continues and the extension reports
  the error.
- The package is `@earendil-works/pi-coding-agent`.
