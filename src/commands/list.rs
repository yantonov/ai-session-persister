use std::io::Write;

use rusqlite::params;

use super::{cell, write_table};
use crate::Result;
use crate::cli::Provider;
use crate::store::Store;

pub fn run(
    store: &Store,
    provider: Option<Provider>,
    limit: u32,
    out: &mut dyn Write,
) -> Result<()> {
    let mut statement = store.connection.prepare(
        "SELECT provider, external_id, updated_at, cwd, title FROM sessions
         WHERE ?1 IS NULL OR provider = ?1
         ORDER BY updated_at DESC NULLS LAST, id DESC
         LIMIT ?2",
    )?;
    let sessions = statement.query_map(params![provider.map(Provider::name), limit], |row| {
        (0..5)
            .map(|column| Ok(cell(row.get(column)?)))
            .collect::<rusqlite::Result<Vec<String>>>()
    })?;
    let header = [
        "PROVIDER",
        "SESSION ID",
        "LAST ACTIVITY",
        "DIRECTORY",
        "TITLE",
    ];
    let mut rows = vec![header.map(str::to_owned).to_vec()];
    for session in sessions {
        rows.push(session?);
    }
    write_table(out, &rows, header.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::Session;
    use crate::store::testing::{TestStore, session};

    fn ids(store: &Store, provider: Option<Provider>, limit: u32) -> Vec<String> {
        let mut out = Vec::new();
        run(store, provider, limit, &mut out).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .skip(1)
            .map(|line| line.split_whitespace().nth(1).unwrap().to_owned())
            .collect()
    }

    fn store() -> TestStore {
        let mut store = TestStore::new();
        store.add(
            Provider::Claude,
            session("no-activity", "2026-01-01").without_dates(),
        );
        store.add(Provider::Claude, session("old", "2026-01-01"));
        store.add(Provider::Codex, session("new", "2026-03-01"));
        store.add(Provider::Claude, session("middle", "2026-02-01"));
        store
    }

    #[test]
    fn newest_activity_first_and_unknown_last() {
        assert_eq!(
            ids(&store(), None, 50),
            ["new", "middle", "old", "no-activity"]
        );
    }

    #[test]
    fn provider_filter_and_limit() {
        assert_eq!(ids(&store(), Some(Provider::Codex), 50), ["new"]);
        assert_eq!(ids(&store(), Some(Provider::Claude), 1), ["middle"]);
        assert!(ids(&store(), Some(Provider::Pi), 50).is_empty());
    }

    #[test]
    fn prints_metadata_only() {
        let mut store = TestStore::new();
        store.add(
            Provider::Pi,
            Session {
                cwd: Some("/work".into()),
                title: Some("Fix\tthe \u{1b}[31mbuild".into()),
                ..session("0123456789abcdef-full-id", "2026-01-01")
            },
        );
        let mut out = Vec::new();
        run(&store, None, 50, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "PROVIDER  SESSION ID                LAST ACTIVITY             DIRECTORY  TITLE\n\
             pi        0123456789abcdef-full-id  2026-01-01T00:00:00.000Z  /work      Fix the  [31mbuild\n"
        );
    }
}
