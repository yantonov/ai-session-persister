use std::path::PathBuf;
use std::str::FromStr;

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
        /// claude, codex or pi, or letters that fit only one of them, such as cl
        #[arg(long)]
        provider: Provider,
    },
    /// Import transcript files, or directories recursively
    Ingest {
        /// claude, codex or pi, or letters that fit only one of them, such as cl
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
    /// Print where config.toml belongs, whether or not the file exists
    Location,
    /// Print the hook configuration of a harness
    Hook {
        /// claude, codex or pi, or letters that fit only one of them, such as cl
        #[arg(long)]
        provider: Provider,
    },
}

#[derive(Debug, Subcommand)]
pub enum Session {
    /// List stored sessions, newest first
    List {
        /// claude, codex or pi, or letters that fit only one of them, such as cl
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
        /// claude, codex or pi, or letters that fit only one of them, such as cl
        #[arg(long)]
        provider: Option<Provider>,
        /// Print full session metadata and normalized events as JSON, excluding raw records
        #[arg(long)]
        json: bool,
    },
    /// List the images and documents in a stored session, or save them
    Files {
        /// Full session id, or a unique prefix of it
        #[arg(long, value_name = "ID", value_parser = NonEmptyStringValueParser::new())]
        session_id: String,
        /// claude, codex or pi, or letters that fit only one of them, such as cl
        #[arg(long)]
        provider: Option<Provider>,
        /// Save the files to this directory
        #[arg(long, value_name = "DIR")]
        output: Option<PathBuf>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

impl FromStr for Provider {
    type Err = String;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.to_ascii_lowercase();
        let matches: Vec<Provider> = [Provider::Claude, Provider::Codex, Provider::Pi]
            .into_iter()
            .filter(|provider| is_subsequence(&input, provider.name()))
            .collect();
        match matches[..] {
            [provider] => Ok(provider),
            [] => Err("expected claude, codex or pi".into()),
            _ => {
                let names: Vec<&str> = matches.into_iter().map(Provider::name).collect();
                Err(format!("ambiguous, matches {}", names.join(", ")))
            }
        }
    }
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut rest = haystack.chars();
    needle.chars().all(|wanted| rest.any(|c| c == wanted))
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
            "config location",
            "config hook --provider pi",
            "session list",
            "session list --provider codex --limit 10",
            "session show --session-id 7f0a6f48",
            "session show --session-id my-run --provider pi --json",
            "session files --session-id 7f0a6f48",
            "session files --session-id my-run --provider pi --output dir",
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
            "session files --output dir",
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
    fn provider_is_detected_from_a_unique_subsequence_in_any_case() {
        for (provider, inputs) in [
            (
                Provider::Claude,
                &["claude", "CLAUDE", "cl", "a", "u", "cld", "Cae"][..],
            ),
            (
                Provider::Codex,
                &["codex", "Codex", "co", "o", "x", "cx", "CDX"],
            ),
            (Provider::Pi, &["pi", "PI", "Pi", "p", "I"]),
        ] {
            for input in inputs {
                assert_eq!(input.parse(), Ok(provider), "{input}");
            }
        }
    }

    #[test]
    fn ambiguous_provider_is_rejected_with_its_candidates() {
        for (input, candidates) in [
            ("c", "claude, codex"),
            ("DE", "claude, codex"),
            ("cde", "claude, codex"),
            ("", "claude, codex, pi"),
        ] {
            let expected = format!("ambiguous, matches {candidates}");
            assert_eq!(input.parse::<Provider>(), Err(expected), "{input}");
        }
    }

    #[test]
    fn provider_that_is_no_subsequence_is_rejected() {
        for input in ["cursor", "lc", "ip", "cc", "claudee", "claude ", "pí"] {
            let expected = "expected claude, codex or pi".to_string();
            assert_eq!(input.parse::<Provider>(), Err(expected), "{input}");
        }
    }

    #[test]
    fn every_provider_argument_accepts_a_subsequence() {
        for line in [
            "hook --provider CL",
            "ingest --provider cx a.jsonl",
            "config hook --provider p",
            "session list --provider X",
            "session show --session-id a --provider cld",
        ] {
            assert!(parse(line).is_ok(), "{line}");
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
