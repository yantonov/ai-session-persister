use std::path::PathBuf;

use clap::builder::NonEmptyStringValueParser;
use clap::{Parser, Subcommand, ValueEnum};

use crate::version::VERSION_WITH_COMMIT_HASH;

/// Store Claude Code, Codex and Pi sessions in one normalized SQLite database
#[derive(Debug, Parser)]
#[command(version = VERSION_WITH_COMMIT_HASH)]
pub struct Cli {
    /// Database file; overrides ~/.ai-session-persister/config.toml
    #[arg(long, global = true, value_name = "PATH")]
    pub db: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Read a hook payload on stdin and store the session
    Hook {
        #[arg(long)]
        provider: Provider,
    },
    /// Import transcript files, or directories recursively
    Ingest {
        #[arg(long)]
        provider: Provider,
        #[arg(required = true, value_name = "PATH")]
        paths: Vec<PathBuf>,
    },
    /// Print configuration to apply by hand
    #[command(subcommand)]
    Config(Config),
    /// List or print stored sessions
    #[command(subcommand)]
    Session(Session),
    /// Print statistics about the database
    #[command(subcommand)]
    Stats(Stats),
    /// Export or delete old sessions
    #[command(subcommand)]
    Archive(Archive),
    /// Print the version and the commit this binary was built from
    Version,
}

#[derive(Debug, Subcommand)]
pub enum Config {
    /// Print the current config.toml, or the default one if the file does not exist
    Current,
    /// Print the hook configuration of a harness
    Hook {
        #[arg(long)]
        provider: Provider,
    },
}

#[derive(Debug, Subcommand)]
pub enum Session {
    /// List stored sessions, newest first
    List {
        #[arg(long)]
        provider: Option<Provider>,
        #[arg(long, default_value_t = 50, value_name = "N")]
        limit: u32,
    },
    /// Print one stored session
    Show {
        /// Full session id, or a unique prefix of it
        #[arg(long, value_name = "ID", value_parser = NonEmptyStringValueParser::new())]
        session_id: String,
        #[arg(long)]
        provider: Option<Provider>,
        /// Print everything as JSON, without shortening
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum Stats {
    /// Count stored sessions per period and provider
    Sessions {
        #[arg(long, default_value = "month")]
        per: Period,
    },
    /// Print row counts and sizes of all tables
    Db,
}

#[derive(Debug, Subcommand)]
pub enum Archive {
    /// Copy old sessions to a separate database
    Export {
        /// Age such as 12h, 30d, 6m (months) or 1y
        #[arg(long, value_name = "AGE")]
        older_than: String,
        #[arg(long, value_name = "FILE")]
        output: PathBuf,
    },
    /// Delete old sessions, after confirmation
    Delete {
        /// Age such as 12h, 30d, 6m (months) or 1y
        #[arg(long, value_name = "AGE")]
        older_than: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Provider {
    Claude,
    Codex,
    Pi,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::Pi => "pi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Period {
    Day,
    Week,
    Month,
    Quarter,
    HalfYear,
    Year,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(line: &str) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("ai-session-persister").chain(line.split(' ')))
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn documented_command_lines_parse() {
        for line in [
            "hook --provider claude",
            "--db x.sqlite3 hook --provider codex",
            "ingest --provider pi a.jsonl dir",
            "config current",
            "config hook --provider pi",
            "session list",
            "session list --provider codex --limit 10",
            "session show --session-id 7f0a6f48",
            "session show --session-id my-run --provider pi --json",
            "stats sessions",
            "stats sessions --per half-year",
            "stats db",
            "archive export --older-than 6m --output old.sqlite3",
            "archive delete --older-than 1y",
            "version",
        ] {
            assert!(parse(line).is_ok(), "{line}");
        }
    }

    #[test]
    fn incomplete_or_unknown_arguments_are_rejected() {
        for line in [
            "hook",
            "ingest a.jsonl",
            "ingest --provider claude",
            "config",
            "config hook",
            "hook --provider cursor",
            "session",
            "session show",
            "session show --session-id=",
            "list",
            "show --session-id 7f0a6f48",
            "stats",
            "stats sessions --per decade",
            "archive export --older-than 6m",
            "archive delete",
            "version extra",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn defaults() {
        let Command::Session(Session::List { limit, .. }) = parse("session list").unwrap().command
        else {
            panic!()
        };
        assert_eq!(limit, 50);
        let Command::Stats(Stats::Sessions { per }) = parse("stats sessions").unwrap().command
        else {
            panic!()
        };
        assert_eq!(per, Period::Month);
    }
}
