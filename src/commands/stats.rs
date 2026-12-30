use std::io::Write;

use super::write_table;
use crate::Result;
use crate::cli::Period;
use crate::store::Store;

pub fn sessions(store: &Store, period: Period, out: &mut dyn Write) -> Result<()> {
    let counts = "COUNT(*) FILTER (WHERE provider = 'claude'),
                  COUNT(*) FILTER (WHERE provider = 'codex'),
                  COUNT(*) FILTER (WHERE provider = 'pi'),
                  COUNT(*)";
    let label = label(period);
    let mut statement = store.connection.prepare(&format!(
        "SELECT * FROM (
             SELECT ifnull({label}, 'unknown'), {counts} FROM sessions
             GROUP BY {label} ORDER BY {label} DESC NULLS LAST)
         UNION ALL SELECT 'total', {counts} FROM sessions"
    ))?;
    let counted = statement.query_map([], |row| {
        let mut cells = vec![row.get(0)?];
        for column in 1..5 {
            cells.push(row.get::<_, i64>(column)?.to_string());
        }
        Ok(cells)
    })?;
    let mut rows = vec![table_row(["period", "claude", "codex", "pi", "total"])];
    for row in counted {
        rows.push(row?);
    }
    write_table(out, &rows, 1)
}

pub fn database(store: &Store, out: &mut dyn Write) -> Result<()> {
    let connection = &store.connection;
    let mut rows = vec![table_row(["table", "rows", "size"])];
    for table in ["sessions", "records", "events"] {
        let count: i64 =
            connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?;
        // The size includes the indexes of the table.
        let size: i64 = connection.query_row(
            "SELECT SUM(pgsize) FROM dbstat('main', 1)
             WHERE name IN (SELECT name FROM sqlite_schema WHERE tbl_name = ?1)",
            [table],
            |row| row.get(0),
        )?;
        rows.push(table_row([
            table,
            &count.to_string(),
            &megabytes(size as u64),
        ]));
    }
    write_table(out, &rows, 1)?;

    let free: i64 = connection.query_row(
        "SELECT freelist_count * page_size FROM pragma_freelist_count, pragma_page_size",
        [],
        |row| row.get(0),
    )?;
    let file = connection.path().unwrap_or_default();
    writeln!(
        out,
        "\ndatabase file  {}, of which {} free",
        megabytes(file_size(file)),
        megabytes(free as u64)
    )?;
    writeln!(
        out,
        "WAL file       {}",
        megabytes(file_size(&format!("{file}-wal")))
    )?;
    Ok(())
}

fn file_size(path: &str) -> u64 {
    std::fs::metadata(path).map_or(0, |metadata| metadata.len())
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

fn table_row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.map(str::to_owned).to_vec()
}

/// SQL for the name of the period in which a session started.
fn label(period: Period) -> &'static str {
    match period {
        Period::Day => "strftime('%Y-%m-%d', started_at)",
        Period::Week => "strftime('%G-W%V', started_at)",
        Period::Month => "strftime('%Y-%m', started_at)",
        Period::Quarter => "strftime('%Y-Q', started_at) || ((strftime('%m', started_at) + 2) / 3)",
        Period::HalfYear => {
            "strftime('%Y-H', started_at) || ((strftime('%m', started_at) + 5) / 6)"
        }
        Period::Year => "strftime('%Y', started_at)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Provider;
    use crate::store::testing::{TestStore, session};

    fn table(store: &Store, period: Period) -> Vec<String> {
        let mut out = Vec::new();
        sessions(store, period, &mut out).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    }

    fn store() -> TestStore {
        let mut store = TestStore::new();
        for (index, (provider, day)) in [
            (Provider::Claude, "2026-01-01"),
            (Provider::Codex, "2026-06-30"),
            (Provider::Codex, "2026-07-01"),
            (Provider::Pi, "2026-12-31"),
            (Provider::Pi, "2027-01-01"),
        ]
        .into_iter()
        .enumerate()
        {
            store.add(provider, session(&index.to_string(), day));
        }
        store
    }

    #[test]
    fn every_period() {
        let header = "period claude codex pi total";
        let total = "total 1 2 2 5";
        for (period, rows) in [
            (
                Period::Day,
                &[
                    "2027-01-01 0 0 1 1",
                    "2026-12-31 0 0 1 1",
                    "2026-07-01 0 1 0 1",
                    "2026-06-30 0 1 0 1",
                    "2026-01-01 1 0 0 1",
                ][..],
            ),
            (
                Period::Week,
                // 1 January 2027 is in the last week of 2026.
                &["2026-W53 0 0 2 2", "2026-W27 0 2 0 2", "2026-W01 1 0 0 1"],
            ),
            (
                Period::Month,
                &[
                    "2027-01 0 0 1 1",
                    "2026-12 0 0 1 1",
                    "2026-07 0 1 0 1",
                    "2026-06 0 1 0 1",
                    "2026-01 1 0 0 1",
                ],
            ),
            (
                Period::Quarter,
                &[
                    "2027-Q1 0 0 1 1",
                    "2026-Q4 0 0 1 1",
                    "2026-Q3 0 1 0 1",
                    "2026-Q2 0 1 0 1",
                    "2026-Q1 1 0 0 1",
                ],
            ),
            (
                Period::HalfYear,
                &["2027-H1 0 0 1 1", "2026-H2 0 1 1 2", "2026-H1 1 1 0 2"],
            ),
            (Period::Year, &["2027 0 0 1 1", "2026 1 2 1 4"]),
        ] {
            let expected: Vec<&str> = std::iter::once(header)
                .chain(rows.iter().copied())
                .chain([total])
                .collect();
            assert_eq!(table(&store(), period), expected, "{period:?}");
        }
    }

    #[test]
    fn sessions_without_start_are_unknown_and_last() {
        let mut store = store();
        store.add(Provider::Claude, session("x", "2026-01-01").without_dates());
        let rows = table(&store, Period::Year);
        assert_eq!(rows[3], "unknown 1 0 0 1");
        assert_eq!(rows[4], "total 2 2 2 6");
    }

    #[test]
    fn empty_database_has_only_the_total() {
        assert_eq!(
            table(&TestStore::new(), Period::Month)[1..],
            ["total 0 0 0 0"]
        );
    }

    fn number(text: &str) -> f64 {
        text.parse().unwrap()
    }

    #[test]
    fn database_sizes() {
        let mut store = TestStore::new();
        for id in ["a", "b"] {
            let mut session = session(id, "2026-01-01");
            session.records = vec!["x".repeat(300_000); 3];
            store.add(Provider::Pi, session);
        }
        store
            .connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .unwrap();
        let mut out = Vec::new();
        database(&store, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<Vec<&str>> = text
            .lines()
            .map(|line| line.split_whitespace().collect())
            .collect();
        assert_eq!(lines[1], ["sessions", "2", "0.0", "MB"]);
        assert_eq!(lines[2][..2], ["records", "6"]);
        assert_eq!(lines[3], ["events", "0", "0.0", "MB"]);
        let records = number(lines[2][2]);
        let file = number(lines[5][2]);
        assert!(records >= 1.8 && records <= file, "{text}");
        assert_eq!(lines[6], ["WAL", "file", "0.0", "MB"]);
    }

    #[test]
    fn missing_file_has_no_size() {
        assert_eq!(file_size("missing.db-wal"), 0);
    }
}
