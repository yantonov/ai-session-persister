use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, TransactionBehavior};

use crate::Result;
use crate::store::{Store, private_file_options};

/// `now` is a time that SQLite understands, such as `now` itself.
pub fn export(
    store: &Store,
    now: &str,
    older_than: &str,
    output: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    let connection = &store.connection;
    let cutoff = cutoff(connection, now, older_than)?;
    if count_by_provider(connection, &cutoff)?.is_empty() {
        return Ok(writeln!(out, "no session is older than {cutoff}")?);
    }
    let output = reserve_output(connection, output)?;
    let copied = Store::open(&output).and_then(|store| {
        drop(store);
        copy(connection, &cutoff, &output)
    });
    match copied {
        Ok(count) => Ok(writeln!(
            out,
            "exported {count} sessions with no activity since {cutoff} to {}",
            output.display()
        )?),
        Err(error) => {
            // This run created the file, and it is not complete.
            let _ = std::fs::remove_file(output);
            Err(error)
        }
    }
}

fn reserve_output(connection: &Connection, path: &Path) -> Result<PathBuf> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let mut options = private_file_options();
    options.create_new(true);
    match options.open(path) {
        Ok(_) => return Ok(path.to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && !path.is_dir() => {}
        Err(error) => return Err(format!("{}: {error}", path.display()).into()),
    }
    let suffix: String =
        connection.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
    let mut name = path
        .file_stem()
        .ok_or("missing archive file name")?
        .to_owned();
    name.push(format!("-{suffix}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    let actual = path.with_file_name(name);
    options
        .open(&actual)
        .map_err(|error| format!("{}: {error}", actual.display()))?;
    Ok(actual)
}

fn copy(connection: &Connection, cutoff: &str, output: &Path) -> Result<usize> {
    let output = output.to_str().ok_or("the output path is not Unicode")?;
    connection.execute("ATTACH ?1 AS archive", [output])?;
    let copied = copy_to_attached(connection, cutoff);
    connection.execute("DETACH archive", [])?;
    copied
}

fn copy_to_attached(connection: &Connection, cutoff: &str) -> Result<usize> {
    let transaction = connection.unchecked_transaction()?;
    let count = transaction.execute(
        "INSERT INTO archive.sessions SELECT * FROM main.sessions WHERE updated_at < ?1",
        [cutoff],
    )?;
    for table in ["records", "events"] {
        transaction.execute(
            &format!(
                "INSERT INTO archive.{table} SELECT * FROM main.{table}
                 WHERE session_id IN (SELECT id FROM archive.sessions)"
            ),
            [],
        )?;
    }
    transaction.commit()?;
    Ok(count)
}

/// `answer` is where the confirmation is read from, or nothing when there is no terminal.
pub fn delete(
    store: &mut Store,
    now: &str,
    older_than: &str,
    answer: Option<impl BufRead>,
    out: &mut dyn Write,
) -> Result<()> {
    let cutoff = cutoff(&store.connection, now, older_than)?;
    let counts = count_by_provider(&store.connection, &cutoff)?;
    if counts.is_empty() {
        return Ok(writeln!(out, "no session is older than {cutoff}")?);
    }
    let mut answer = answer.ok_or("deleting needs a confirmation in a terminal")?;

    let total: i64 = counts.iter().map(|(_, count)| count).sum();
    let providers: Vec<String> = counts
        .iter()
        .map(|(provider, count)| format!("{provider} {count}"))
        .collect();
    writeln!(
        out,
        "Database: {}\nSessions with no activity since {cutoff}: {total}\n  {}\n\
         To keep a copy, answer no and run archive export first.",
        store.connection.path().unwrap_or_default(),
        providers.join(", ")
    )?;
    write!(out, "Delete them permanently? (yes/no): ")?;
    out.flush()?;
    let mut line = String::new();
    answer.read_line(&mut line)?;
    if line.trim() != "yes" {
        return Ok(writeln!(out, "nothing was deleted")?);
    }

    let transaction = store
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let deleted = transaction.execute("DELETE FROM sessions WHERE updated_at < ?1", [&cutoff])?;
    transaction.commit()?;
    compact(&store.connection)
        .map_err(|error| format!("deleted {deleted} sessions, but compacting failed: {error}"))?;
    writeln!(out, "deleted {deleted} sessions")?;
    Ok(out.flush()?)
}

/// Deleted rows stay readable in the database file and its WAL until both are rewritten.
fn compact(connection: &Connection) -> Result<()> {
    connection.execute_batch("VACUUM")?;
    let blocked: bool =
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if blocked {
        return Err("another process is using the database".into());
    }
    Ok(())
}

/// The time before which a session has to be inactive, in the format of `updated_at`.
fn cutoff(connection: &Connection, now: &str, age: &str) -> Result<String> {
    // `floor` keeps one month before 31 March in February.
    let cutoff: Option<String> = connection.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?1, ?2, 'floor')",
        [now, &modifier(age)?],
        |row| row.get(0),
    )?;
    cutoff.ok_or_else(|| format!("{age} is too long ago").into())
}

fn modifier(age: &str) -> Result<String> {
    let invalid = || format!("invalid age {age}: use a number and h, d, m (months) or y");
    let (unit_start, unit) = age.char_indices().next_back().ok_or_else(invalid)?;
    let unit = match unit {
        'h' => "hours",
        'd' => "days",
        'm' => "months",
        'y' => "years",
        _ => return Err(invalid().into()),
    };
    let digits = &age[..unit_start];
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid().into());
    }
    match digits.parse::<u32>() {
        Ok(number) if number > 0 => Ok(format!("-{number} {unit}")),
        _ => Err(invalid().into()),
    }
}

fn count_by_provider(connection: &Connection, cutoff: &str) -> Result<Vec<(String, i64)>> {
    let mut statement = connection.prepare(
        "SELECT provider, COUNT(*) FROM sessions WHERE updated_at < ?1
         GROUP BY provider ORDER BY provider",
    )?;
    let counts = statement.query_map([cutoff], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(counts.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Provider;
    use crate::normalize::Event;
    use crate::store::testing::{TestStore, session};

    const NOW: &str = "2026-12-30T10:00:00Z";

    fn store() -> TestStore {
        let mut store = TestStore::new();
        for (id, day) in [
            ("old", "2025-01-01"),
            ("at-cutoff", "2025-12-30T10:00:00Z"),
            ("new", "2026-12-01"),
        ] {
            let mut session = session(id, day);
            session.events = vec![Event {
                line_no: 1,
                text: Some(format!("secret of {id}")),
                ..Event::default()
            }];
            store.add(Provider::Claude, session);
        }
        store.add(
            Provider::Pi,
            session("undated", "2020-01-01").without_dates(),
        );
        store
    }

    fn ids(store: &Store) -> String {
        store
            .connection
            .query_row(
                "SELECT ifnull(group_concat(external_id, ' ' ORDER BY id), '') FROM sessions",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn every_unit_and_the_end_of_a_month() {
        let connection = Connection::open_in_memory().unwrap();
        for (now, age, expected) in [
            ("2026-03-31T10:00:00Z", "12h", "2026-03-30T22:00:00.000Z"),
            ("2026-03-31T10:00:00Z", "30d", "2026-03-01T10:00:00.000Z"),
            ("2026-03-31T10:00:00Z", "1m", "2026-02-28T10:00:00.000Z"),
            ("2026-03-31T10:00:00Z", "13m", "2025-02-28T10:00:00.000Z"),
            ("2028-02-29T10:00:00Z", "1y", "2027-02-28T10:00:00.000Z"),
        ] {
            assert_eq!(cutoff(&connection, now, age).unwrap(), expected, "{age}");
        }
    }

    #[test]
    fn invalid_ages_are_rejected() {
        let connection = Connection::open_in_memory().unwrap();
        for age in [
            "",
            "d",
            "0d",
            "5x",
            "-1d",
            "+1d",
            "1.5m",
            "1 d",
            "1M",
            "10",
            "9999y",
            "5000000000d",
            "1é",
        ] {
            assert!(cutoff(&connection, NOW, age).is_err(), "{age}");
        }
    }

    #[test]
    fn export_copies_old_sessions_only() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("nested/old.sqlite3");
        let store = store();
        let mut out = Vec::new();
        export(&store, NOW, "1y", &output, &mut out).unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .starts_with("exported 1 sessions with no activity since 2025-12-30T10:00:00.000Z")
        );
        assert_eq!(ids(&store), "old at-cutoff new undated");

        let exported = Store::open(&output).unwrap();
        assert_eq!(ids(&exported), "old");
        let content: String = exported
            .connection
            .query_row(
                "SELECT raw || ', ' || text FROM records JOIN events USING (session_id, line_no)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(content, "record of old, secret of old");
    }

    #[test]
    fn export_skips_taken_names_and_reports_the_path_it_used() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("mine.txt");
        std::fs::write(&output, "mine").unwrap();
        let mut out = Vec::new();
        export(&store(), NOW, "1y", &output, &mut out).unwrap();
        let report = String::from_utf8(out).unwrap();
        let actual = Path::new(report.trim_end().split_once(" to ").unwrap().1);
        assert_eq!(actual.parent(), Some(directory.path()));
        let name = actual.file_name().unwrap().to_str().unwrap();
        let suffix = name
            .strip_prefix("mine-")
            .unwrap()
            .strip_suffix(".txt")
            .unwrap();
        assert_eq!(suffix.len(), 32);
        assert!(suffix.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(ids(&Store::open_existing(actual).unwrap()), "old");
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "mine");
    }

    #[test]
    fn export_without_old_sessions_creates_no_file() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("old.sqlite3");
        export(&store(), NOW, "10y", &output, &mut Vec::new()).unwrap();
        assert!(!output.exists());
    }

    fn delete_with(store: &mut Store, age: &str, answer: &str) -> String {
        let mut out = Vec::new();
        delete(store, NOW, age, Some(answer.as_bytes()), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn only_yes_deletes() {
        let mut store = store();
        for answer in ["no\n", "y\n", "YES\n", "\n", "", "yes please\n"] {
            let text = delete_with(&mut store, "1y", answer);
            assert!(text.ends_with("nothing was deleted\n"), "{answer}: {text}");
        }
        assert_eq!(ids(&store), "old at-cutoff new undated");

        let text = delete_with(&mut store, "1y", "yes\r\n");
        assert!(
            text.contains("since 2025-12-30T10:00:00.000Z: 1\n  claude 1\n"),
            "{text}"
        );
        assert!(text.ends_with("deleted 1 sessions\n"), "{text}");
        assert_eq!(ids(&store), "at-cutoff new undated");
    }

    #[test]
    fn without_a_terminal_nothing_is_deleted() {
        let mut store = store();
        let result = delete(
            &mut store,
            NOW,
            "1y",
            None::<std::io::Empty>,
            &mut Vec::new(),
        );
        assert!(result.is_err());
        assert_eq!(ids(&store), "old at-cutoff new undated");
    }

    #[test]
    fn no_match_means_no_question() {
        let text = delete_with(&mut store(), "10y", "yes\n");
        assert_eq!(text, "no session is older than 2016-12-30T10:00:00.000Z\n");
    }

    /// Resumes a session at the moment the question is answered.
    struct ResumeThenYes<'a>(&'a Path);

    impl std::io::Read for ResumeThenYes<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let mut other = Store::open(self.0).unwrap();
            other
                .capture(Provider::Claude, "file", |_| {
                    Ok(session("old", "2026-12-30"))
                })
                .unwrap();
            buffer[..4].copy_from_slice(b"yes\n");
            Ok(4)
        }
    }

    #[test]
    fn session_resumed_during_the_question_is_kept() {
        let mut store = store();
        let path = store.connection.path().unwrap().to_owned();
        let answer = std::io::BufReader::new(ResumeThenYes(Path::new(&path)));
        let mut out = Vec::new();
        delete(&mut store, NOW, "1y", Some(answer), &mut out).unwrap();
        assert!(
            String::from_utf8(out)
                .unwrap()
                .ends_with("deleted 0 sessions\n")
        );
        assert_eq!(ids(&store), "old at-cutoff new undated");
    }

    #[test]
    fn failed_output_after_confirmation_does_not_skip_compaction() {
        let mut store = store();
        let prompt = delete_with(&mut store, "1y", "no\n");
        let mut buffer = vec![0; prompt.strip_suffix("nothing was deleted\n").unwrap().len()];
        let result = delete(
            &mut store,
            NOW,
            "1y",
            Some(&b"yes\n"[..]),
            &mut buffer.as_mut_slice(),
        );
        assert!(result.is_err());
        assert_eq!(ids(&store), "at-cutoff new undated");
        let wal = format!("{}-wal", store.connection.path().unwrap());
        assert_eq!(std::fs::metadata(wal).unwrap().len(), 0);
    }

    #[test]
    fn deleted_text_is_gone_from_the_files() {
        let mut store = store();
        let path = store.connection.path().unwrap().to_owned();
        let contains = |text: &str| {
            [path.clone(), format!("{path}-wal")].iter().any(|file| {
                let content = std::fs::read(file).unwrap();
                content
                    .windows(text.len())
                    .any(|part| part == text.as_bytes())
            })
        };
        assert!(contains("secret of old"));
        delete_with(&mut store, "1y", "yes\n");
        assert!(!contains("secret of old"));
        assert!(!contains("record of old"));
        assert!(contains("secret of new"));
    }
}
