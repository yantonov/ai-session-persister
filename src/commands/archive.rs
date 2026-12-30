use std::io::Write;
use std::path::Path;

use rusqlite::Connection;

use crate::Result;
use crate::store::Store;

/// `now` is a time that SQLite understands, such as `now` itself.
pub fn export(
    store: &Store,
    now: &str,
    older_than: &str,
    output: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    if output.exists() {
        return Err(format!("{} exists already", output.display()).into());
    }
    let connection = &store.connection;
    let cutoff = cutoff(connection, now, older_than)?;
    if count_by_provider(connection, &cutoff)?.is_empty() {
        return Ok(writeln!(out, "no session is older than {cutoff}")?);
    }
    drop(Store::open(output)?);
    let copied = copy(connection, &cutoff, output);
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
        let output = directory.path().join("old.sqlite3");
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
    fn export_does_not_touch_an_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("mine.txt");
        std::fs::write(&output, "mine").unwrap();
        assert!(export(&store(), NOW, "1y", &output, &mut Vec::new()).is_err());
        assert_eq!(std::fs::read_to_string(&output).unwrap(), "mine");
    }

    #[test]
    fn export_without_old_sessions_creates_no_file() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("old.sqlite3");
        export(&store(), NOW, "10y", &output, &mut Vec::new()).unwrap();
        assert!(!output.exists());
    }
}
