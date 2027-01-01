use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, params};

use crate::Result;
use crate::cli::Provider;
use crate::normalize::Session;

const SCHEMA: &str = include_str!("schema.sql");
const APPLICATION_ID: i64 = 0x41495350; // AISP
const SCHEMA_VERSION: i64 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
const NOT_A_SESSION_DATABASE: &str = "not a session database";

pub struct Store {
    pub connection: Connection,
}

impl Store {
    /// Opens the database and creates it, with its directory, when it does not exist.
    pub fn open(path: &Path) -> Result<Store> {
        Self::open_with_timeout(path, BUSY_TIMEOUT)
            .map_err(|error| format!("{}: {error}", path.display()).into())
    }

    /// Opens a database to use what is in it, so a mistyped path is an error, not an empty database.
    pub fn open_existing(path: &Path) -> Result<Store> {
        if !path.exists() {
            return Err(format!(
                "{}: no such database; hook and ingest create it",
                path.display()
            )
            .into());
        }
        require_application_id(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::open(path)
    }

    fn open_with_timeout(path: &Path, timeout: Duration) -> Result<Store> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        private_file_options().create(true).open(path)?;
        let connection = Connection::open(path)?;
        connection.busy_timeout(timeout)?;
        // Before the switch to WAL, which would already change a database of another program.
        // A concurrent first hook can initialize the database between these reads.
        let snapshot = connection.unchecked_transaction()?;
        match application_id(&snapshot)? {
            APPLICATION_ID => {}
            0 if schema_version(&snapshot)? == 0 && is_empty(&snapshot)? => {}
            _ => return Err(NOT_A_SESSION_DATABASE.into()),
        }
        snapshot.commit()?;
        connection.pragma_update(None, "foreign_keys", true)?;
        use_wal(&connection, timeout)?;
        let mut store = Store { connection };
        store.create_schema()?;
        Ok(store)
    }

    fn create_schema(&mut self) -> Result<()> {
        if schema_version(&self.connection)? == SCHEMA_VERSION {
            return Ok(());
        }
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another process may have created the schema while this one waited for the lock.
        match schema_version(&transaction)? {
            0 => transaction.execute_batch(SCHEMA)?,
            SCHEMA_VERSION => {}
            other => return Err(format!("unsupported schema version {other}").into()),
        }
        Ok(transaction.commit()?)
    }

    /// Replaces the stored copy of a session with what `read` returns, unless that is only the
    /// beginning of the stored copy.
    ///
    /// `read` runs while this process holds the write lock. If it ran earlier, a process that
    /// waited for the lock could overwrite a newer copy with an older one.
    pub fn capture(
        &mut self,
        provider: Provider,
        source_path: &str,
        read: impl FnOnce(&Connection) -> Result<Session>,
    ) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let session = read(&transaction)?;
        if is_older_copy(&transaction, provider, &session)? {
            return Ok(());
        }
        let id = upsert_session(&transaction, provider, source_path, &session)?;
        transaction.execute("DELETE FROM records WHERE session_id = ?1", [id])?;
        insert_records(&transaction, id, &session)?;
        insert_events(&transaction, id, &session)?;
        Ok(transaction.commit()?)
    }
}

fn is_older_copy(connection: &Connection, provider: Provider, session: &Session) -> Result<bool> {
    let mut statement = connection.prepare(
        "SELECT raw FROM records JOIN sessions ON sessions.id = session_id
         WHERE provider = ?1 AND external_id = ?2 ORDER BY line_no",
    )?;
    let stored = statement
        .query_map(params![provider.name(), session.external_id], |row| {
            row.get(0)
        })?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    // Splitting on LF leaves the CR of a CRLF line ending in the raw record.
    fn content(line: &str) -> &str {
        line.strip_suffix('\r').unwrap_or(line)
    }
    Ok(stored.len() > session.records.len()
        && stored
            .iter()
            .zip(&session.records)
            .all(|(a, b)| content(a) == content(b)))
}

fn upsert_session(
    connection: &Connection,
    provider: Provider,
    source_path: &str,
    session: &Session,
) -> Result<i64> {
    Ok(connection.query_row(
        "INSERT INTO sessions(provider, external_id, cwd, parent_external_id, title, model,
                              started_at, updated_at, source_path)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6,
                 strftime('%Y-%m-%dT%H:%M:%fZ', ?7), strftime('%Y-%m-%dT%H:%M:%fZ', ?8), ?9)
         ON CONFLICT(provider, external_id) DO UPDATE SET
             cwd = excluded.cwd,
             parent_external_id = excluded.parent_external_id,
             title = excluded.title,
             model = excluded.model,
             started_at = excluded.started_at,
             updated_at = excluded.updated_at,
             source_path = excluded.source_path
         RETURNING id",
        params![
            provider.name(),
            session.external_id,
            session.cwd,
            session.parent_external_id,
            session.title,
            session.model,
            session.started_at,
            session.updated_at,
            source_path,
        ],
        |row| row.get(0),
    )?)
}

fn insert_records(connection: &Connection, session_id: i64, session: &Session) -> Result<()> {
    let mut insert = connection.prepare("INSERT INTO records VALUES (?1, ?2, ?3)")?;
    for (index, raw) in session.records.iter().enumerate() {
        insert.execute(params![session_id, index as i64 + 1, raw])?;
    }
    Ok(())
}

fn insert_events(connection: &Connection, session_id: i64, session: &Session) -> Result<()> {
    let mut insert = connection.prepare(
        "INSERT INTO events(session_id, line_no, block_no, kind, timestamp, role, text, model,
                            usage_json, native_id, native_parent_id, tool_call_id, tool_name,
                            is_error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
    )?;
    for event in &session.events {
        insert.execute(params![
            session_id,
            event.line_no as i64,
            event.block_no as i64,
            event.kind.name(),
            event.timestamp,
            event.role,
            event.text,
            event.model,
            event.usage_json,
            event.native_id,
            event.native_parent_id,
            event.tool_call_id,
            event.tool_name,
            event.is_error,
        ])?;
    }
    Ok(())
}

/// SQLite does not apply the busy timeout to this switch, which matters when several
/// processes open a new database together.
fn use_wal(connection: &Connection, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match connection.pragma_update(None, "journal_mode", "WAL") {
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return Ok(result?),
        }
    }
}

/// Opening a database for use creates a missing schema, which must not happen when a command
/// only uses what is there.
fn require_application_id(path: &Path) -> Result<()> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if application_id(&connection)? == APPLICATION_ID {
        Ok(())
    } else {
        Err(NOT_A_SESSION_DATABASE.into())
    }
}

fn is_empty(connection: &Connection) -> Result<bool> {
    Ok(
        connection.query_row("SELECT COUNT(*) = 0 FROM sqlite_schema", [], |row| {
            row.get(0)
        })?,
    )
}

fn application_id(connection: &Connection) -> Result<i64> {
    Ok(connection.pragma_query_value(None, "application_id", |row| row.get(0))?)
}

fn schema_version(connection: &Connection) -> Result<i64> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Sessions can contain secrets, so only the user may read the file. SQLite gives its WAL
/// file the same mode.
pub(crate) fn private_file_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// A store in a temporary directory.
    pub struct TestStore {
        store: Store,
        _directory: tempfile::TempDir,
    }

    impl TestStore {
        pub fn new() -> Self {
            let directory = tempfile::tempdir().unwrap();
            let store = Store::open(&directory.path().join("test.db")).unwrap();
            TestStore {
                store,
                _directory: directory,
            }
        }

        pub fn add(&mut self, provider: Provider, session: Session) {
            self.store
                .capture(provider, "file", |_| Ok(session))
                .unwrap();
        }
    }

    impl std::ops::Deref for TestStore {
        type Target = Store;
        fn deref(&self) -> &Store {
            &self.store
        }
    }

    impl std::ops::DerefMut for TestStore {
        fn deref_mut(&mut self) -> &mut Store {
            &mut self.store
        }
    }

    impl Session {
        pub fn without_dates(self) -> Session {
            Session {
                started_at: None,
                updated_at: None,
                ..self
            }
        }
    }

    /// A session with one record, active on one day.
    pub fn session(id: &str, day: &str) -> Session {
        Session {
            external_id: id.into(),
            started_at: Some(day.into()),
            updated_at: Some(day.into()),
            records: vec![format!("record of {id}")],
            ..Session::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{Event, Kind};

    fn session(id: &str, lines: usize) -> Session {
        Session {
            external_id: id.into(),
            started_at: Some("2026-01-01T00:00:00Z".into()),
            records: (1..=lines).map(|line| format!("line {line}")).collect(),
            events: (1..=lines)
                .map(|line_no| Event {
                    line_no,
                    text: Some(format!("text {line_no}")),
                    ..Event::default()
                })
                .collect(),
            ..Session::default()
        }
    }

    fn capture(store: &mut Store, provider: Provider, session: &Session) {
        store
            .capture(provider, "file", |_| Ok(session.clone()))
            .unwrap();
    }

    fn all_rows(store: &Store) -> String {
        store
            .connection
            .query_row(
                "SELECT group_concat(concat_ws('|', s.id, s.provider, s.external_id, s.started_at,
                                               r.line_no, r.raw, e.kind, e.text), char(10))
                 FROM sessions s JOIN records r ON r.session_id = s.id
                 LEFT JOIN events e ON e.session_id = s.id AND e.line_no = r.line_no",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn count(connection: &Connection, table: &str) -> i64 {
        connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    }

    #[test]
    fn creates_directory_and_schema_once() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("new/sessions.sqlite3");
        for _ in 0..2 {
            let store = Store::open(&path).unwrap();
            assert_eq!(application_id(&store.connection).unwrap(), APPLICATION_ID);
            assert_eq!(schema_version(&store.connection).unwrap(), 1);
            let names: String = store
                .connection
                .query_row(
                    "SELECT group_concat(name, ' ' ORDER BY name) FROM sqlite_schema
                     WHERE sql IS NOT NULL",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(names, "events events_tool_call records sessions tool_calls");
        }
    }

    #[test]
    fn newer_schema_is_an_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("db");
        let store = Store::open(&path).unwrap();
        store
            .connection
            .pragma_update(None, "user_version", 2)
            .unwrap();
        drop(store);
        let error = Store::open(&path).err().unwrap().to_string();
        assert!(error.contains("schema version 2"), "{error}");
    }

    #[test]
    fn schema_is_the_documented_one() {
        let document = include_str!("../doc/schema.md").replace("\r\n", "\n");
        let documented = document
            .split("```sql\n")
            .nth(1)
            .and_then(|rest| rest.split("```").next())
            .unwrap();
        assert_eq!(SCHEMA.replace("\r\n", "\n"), documented);
    }

    #[test]
    fn deleting_a_session_deletes_its_rows() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("db")).unwrap();
        store
            .connection
            .execute_batch(
                "INSERT INTO sessions(id, provider, external_id, source_path)
                     VALUES (1, 'pi', 'a', 'f');
                 INSERT INTO records VALUES (1, 1, '{}');
                 INSERT INTO events(session_id, line_no, block_no, kind)
                     VALUES (1, 1, 0, 'message');
                 DELETE FROM sessions;",
            )
            .unwrap();
        assert_eq!(count(&store.connection, "records"), 0);
        assert_eq!(count(&store.connection, "events"), 0);
    }

    #[test]
    fn capturing_twice_leaves_identical_rows() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Claude, &session("a", 2));
        let first = all_rows(&store);
        capture(&mut store, Provider::Claude, &session("a", 2));
        assert_eq!(all_rows(&store), first);
        assert_eq!(
            first,
            "1|claude|a|2026-01-01T00:00:00.000Z|1|line 1|message|text 1\n\
             1|claude|a|2026-01-01T00:00:00.000Z|2|line 2|message|text 2"
        );
    }

    #[test]
    fn longer_transcript_replaces_shorter_one() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Claude, &session("a", 1));
        capture(&mut store, Provider::Claude, &session("a", 3));
        assert_eq!(count(&store.connection, "sessions"), 1);
        assert_eq!(count(&store.connection, "records"), 3);
        assert_eq!(count(&store.connection, "events"), 3);
    }

    #[test]
    fn older_copy_of_a_transcript_changes_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Claude, &session("a", 3));
        let newest = all_rows(&store);
        capture(&mut store, Provider::Claude, &session("a", 1));
        assert_eq!(all_rows(&store), newest);
    }

    #[test]
    fn rewritten_transcript_replaces_a_longer_one() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Claude, &session("a", 3));
        let mut rewritten = session("a", 2);
        rewritten.records[1] = "rewritten".into();
        capture(&mut store, Provider::Claude, &rewritten);
        assert_eq!(count(&store.connection, "records"), 2);
    }

    #[test]
    fn failed_read_keeps_the_previous_capture() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Pi, &session("a", 2));
        let result = store.capture(Provider::Pi, "file", |_| Err("unreadable".into()));
        assert_eq!(result.unwrap_err().to_string(), "unreadable");
        assert_eq!(count(&store.connection, "records"), 2);
    }

    #[test]
    fn same_id_under_two_providers_is_two_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        capture(&mut store, Provider::Claude, &session("a", 1));
        capture(&mut store, Provider::Pi, &session("a", 1));
        assert_eq!(count(&store.connection, "sessions"), 2);
    }

    #[test]
    fn tool_calls_view_pairs_calls_with_results() {
        let tool = |line_no, kind, id: &str, text: &str| Event {
            line_no,
            kind,
            tool_call_id: Some(id.into()),
            text: Some(text.into()),
            ..Event::default()
        };
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(&directory.path().join("db")).unwrap();
        let mut session = session("a", 3);
        session.events = vec![
            tool(1, Kind::ToolCall, "done", "{}"),
            tool(2, Kind::ToolCall, "interrupted", "{}"),
            tool(3, Kind::ToolResult, "done", "output"),
        ];
        capture(&mut store, Provider::Codex, &session);
        let rows: String = store
            .connection
            .query_row(
                "SELECT group_concat(tool_call_id || '=' || ifnull(result, 'NULL'), ' '
                                     ORDER BY tool_call_id)
                 FROM tool_calls",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rows, "done=output interrupted=NULL");
    }

    #[test]
    fn locked_database_is_an_error_after_the_timeout() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("db");
        let holder = Store::open(&path).unwrap();
        holder.connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        let mut store = Store::open_with_timeout(&path, Duration::from_millis(20)).unwrap();
        let result = store.capture(Provider::Pi, "file", |_| Ok(session("a", 1)));
        assert!(result.unwrap_err().to_string().contains("locked"));
    }
}
