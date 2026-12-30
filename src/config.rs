use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Result;

const DIRECTORY: &str = ".ai-session-persister";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    db: Option<PathBuf>,
}

pub fn home() -> Result<PathBuf> {
    std::env::home_dir().ok_or_else(|| "the home directory is unknown".into())
}

pub fn file(home: &Path) -> PathBuf {
    home.join(DIRECTORY).join("config.toml")
}

/// The first of: the command line, the config file, the default location.
pub fn database(from_command_line: Option<PathBuf>, home: &Path) -> Result<PathBuf> {
    if let Some(db) = from_command_line {
        return Ok(db);
    }
    let from_file = read_config(&file(home))?;
    Ok(from_file.unwrap_or_else(|| home.join(DIRECTORY).join("sessions.sqlite3")))
}

/// The content of a config file that selects the database in use.
pub fn current(from_command_line: Option<PathBuf>, home: &Path) -> Result<String> {
    let db = std::path::absolute(database(from_command_line, home)?)?;
    Ok(toml::to_string(&Config { db: Some(db) })?)
}

fn read_config(path: &Path) -> Result<Option<PathBuf>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display()).into()),
    };
    let config: Config =
        toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    match config.db {
        Some(db) if !db.is_absolute() => {
            Err(format!("{}: db must be an absolute path", path.display()).into())
        }
        db => Ok(db),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn home_with_config(text: &str) -> TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(DIRECTORY)).unwrap();
        std::fs::write(home.path().join(DIRECTORY).join("config.toml"), text).unwrap();
        home
    }

    fn absolute(name: &str) -> PathBuf {
        std::path::absolute(name).unwrap()
    }

    fn config_with_db(db: &Path) -> String {
        format!("db = '{}'", db.display())
    }

    #[test]
    fn default_without_config_file() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            database(None, home.path()).unwrap(),
            home.path().join(DIRECTORY).join("sessions.sqlite3")
        );
    }

    #[test]
    fn default_when_config_file_is_empty() {
        let home = home_with_config("");
        assert!(
            database(None, home.path())
                .unwrap()
                .ends_with("sessions.sqlite3")
        );
    }

    #[test]
    fn config_file_overrides_default() {
        let home = home_with_config(&config_with_db(&absolute("from-config")));
        assert_eq!(
            database(None, home.path()).unwrap(),
            absolute("from-config")
        );
    }

    #[test]
    fn command_line_overrides_config_file() {
        let home = home_with_config(&config_with_db(&absolute("from-config")));
        assert_eq!(
            database(Some("from-cli".into()), home.path()).unwrap(),
            PathBuf::from("from-cli")
        );
    }

    #[test]
    fn current_config_selects_the_same_database_when_saved() {
        let default = tempfile::tempdir().unwrap();
        let configured = home_with_config(&config_with_db(&absolute("from-config")));
        for (from_command_line, home) in [
            (None, &default),
            (None, &configured),
            (Some(absolute("from-cli")), &configured),
        ] {
            let expected = database(from_command_line.clone(), home.path()).unwrap();
            let saved = home_with_config(&current(from_command_line, home.path()).unwrap());
            assert_eq!(database(None, saved.path()).unwrap(), expected);
        }
    }

    #[test]
    fn current_config_makes_a_relative_path_absolute() {
        let home = tempfile::tempdir().unwrap();
        let saved = home_with_config(&current(Some("from-cli".into()), home.path()).unwrap());
        assert_eq!(database(None, saved.path()).unwrap(), absolute("from-cli"));
    }

    #[test]
    fn invalid_config_files_are_errors_that_name_the_file() {
        for text in ["db = ", "database = 'x'", "db = 'relative.sqlite3'"] {
            let home = home_with_config(text);
            let error = database(None, home.path()).unwrap_err().to_string();
            assert!(error.contains("config.toml"), "{text}: {error}");
        }
    }
}
