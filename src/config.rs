use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::Result;

const DIRECTORY: &str = ".ai-session-persister";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    db: Option<PathBuf>,
}

pub fn home() -> Result<PathBuf> {
    std::env::home_dir().ok_or_else(|| "the home directory is unknown".into())
}

/// The first of: the command line, the config file, the default location.
pub fn database(from_command_line: Option<PathBuf>, home: &Path) -> Result<PathBuf> {
    if let Some(db) = from_command_line {
        return Ok(db);
    }
    let directory = home.join(DIRECTORY);
    let from_file = read_config(&directory.join("config.toml"))?;
    Ok(from_file.unwrap_or_else(|| directory.join("sessions.sqlite3")))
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
    fn invalid_config_files_are_errors_that_name_the_file() {
        for text in ["db = ", "database = 'x'", "db = 'relative.sqlite3'"] {
            let home = home_with_config(text);
            let error = database(None, home.path()).unwrap_err().to_string();
            assert!(error.contains("config.toml"), "{text}: {error}");
        }
    }
}
