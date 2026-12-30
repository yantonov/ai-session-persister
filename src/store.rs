use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};

use crate::Result;

const SCHEMA: &str = include_str!("schema.sql");
const SCHEMA_VERSION: i64 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Store {
    pub connection: Connection,
}

impl Store {
    /// Opens the database and creates it, with its directory, when it does not exist.
    pub fn open(path: &Path) -> Result<Store> {
        Self::open_with_timeout(path, BUSY_TIMEOUT)
            .map_err(|error| format!("{}: {error}", path.display()).into())
    }

    fn open_with_timeout(path: &Path, timeout: Duration) -> Result<Store> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        create_private_file(path)?;
        let connection = Connection::open(path)?;
        // The timeout comes first so that the switch to WAL also waits for other processes.
        connection.busy_timeout(timeout)?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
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
}

fn schema_version(connection: &Connection) -> Result<i64> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Sessions can contain secrets, so only the user may read the file. SQLite gives its WAL
/// file the same mode.
fn create_private_file(path: &Path) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
