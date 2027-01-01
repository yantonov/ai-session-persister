# Concurrency

There is no daemon. Every hook call is a separate short-lived process, and several can run
at once: parallel sessions, subagents that finish together, or an `ingest` while sessions
are active. They coordinate only through SQLite.

## Connection settings

Set on every connection, in this order:

```sql
PRAGMA busy_timeout = 10000;
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
```

SQLite does not apply `busy_timeout` to the switch to WAL, so that statement is retried for
the same 10 seconds. It matters when several hooks open a new database together. WAL
lets `session list`, `session show` and analysis queries read while a hook writes.

The database must be on a local disk. SQLite WAL mode does not work on network
filesystems.

## Capture transaction

Each transcript is stored in one transaction:

1. `BEGIN IMMEDIATE`. This takes the write lock; other writers wait.
2. Read and parse the transcript.
3. Stop if the transcript is only the beginning of the stored one: it is an older copy.
4. Insert the session, or update it on `(provider, external_id)`. Its `id` does not change.
5. Delete the session's records. Its events go with them.
6. Insert the new records and events.
7. `COMMIT`.

**The transcript is read after the lock is taken.** If it were read before, a slow process
could wait for the lock with an old copy and then overwrite a newer one.

**A capture replaces the session.** Storing the same transcript twice gives the same rows,
so repeated and overlapping hooks are harmless. Line numbers are stable while a transcript
is only appended to, so event keys are too.

**An older copy changes nothing.** A shorter transcript is skipped when its lines match
the beginning of the stored transcript. The comparison treats LF and CRLF as equivalent
and leaves raw records unchanged. A shorter transcript with different content replaces
the stored one.

**`ingest` uses one transaction per file**, so hooks can run between files of a large
import.

**Schema creation also runs under `BEGIN IMMEDIATE`** and checks `user_version` after
taking the lock. Two first hooks can start at the same moment.

## Archive

`archive export` copies in one transaction, so the copy is a consistent snapshot.

`archive delete` counts matching sessions without saving their IDs. It holds no lock while
it waits for the answer. After `yes`, it starts a `BEGIN IMMEDIATE` transaction and deletes
every session that matches `updated_at < cutoff` using the original cutoff. Changes committed
between the count and the transaction can increase or decrease the number deleted.

It then runs `VACUUM` and
`PRAGMA wal_checkpoint(TRUNCATE)`, which remove the deleted text from the database and the
WAL file. Hooks wait while `VACUUM` runs.

## Cost of holding the lock

The whole transcript is read on every call. There is no offset tracking: transcripts are
at most tens of megabytes, so incremental reads are not worth their failure modes.

## Failures

| Case | Result |
|---|---|
| The lock is not free within 10 seconds | exit code 1; the next capture of the session stores everything |
| The harness kills the hook at its timeout | SQLite rolls back; the previous capture stays intact |
| The last transcript line has no newline | capture it if it is a complete JSON object, otherwise skip it until the next capture |

Codex allows `SessionEnd` hooks at most 3 seconds, which is shorter than the busy timeout.
A kill there is safe for the reason above.

## What a capture can miss

Claude Code writes the transcript asynchronously and documents that it may lag, so a `Stop`
capture can miss the end of the turn. The next hook call picks up the missing lines,
`SessionEnd` covers the last turn, and `ingest` covers a crash.
