mod cli;
mod commands;
mod config;
mod normalize;
mod store;
mod version;

use std::io::{BufWriter, ErrorKind, IsTerminal, Write};
use std::process::ExitCode;

use clap::Parser;

use cli::{Archive, Cli, Command, Config, Session, Stats};
use store::Store;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            // clap uses 2 for bad arguments, which harnesses read as "keep working".
            return ExitCode::from(u8::from(error.use_stderr()));
        }
    };
    let mut out = BufWriter::new(std::io::stdout().lock());
    match run(cli, &mut out).and_then(|()| Ok(out.flush()?)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if is_closed_pipe(&*error) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = out.flush();
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The reader stopped early, as in `session list | head`.
fn is_closed_pipe(error: &(dyn std::error::Error + 'static)) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == ErrorKind::BrokenPipe)
}

fn run(cli: Cli, out: &mut dyn Write) -> Result<()> {
    let database = || config::database(cli.db.clone(), &config::home()?);
    let open = || Store::open(&database()?);
    let open_existing = || Store::open_existing(&database()?);
    match cli.command {
        Command::Hook { provider } => {
            let payload = std::io::read_to_string(std::io::stdin())?;
            commands::hook::run(open, provider, &payload, &config::home()?, out)
        }
        Command::Config(Config::Current) => {
            let config = config::current(cli.db, &config::home()?)?;
            Ok(write!(out, "{config}")?)
        }
        Command::Config(Config::Location) => Ok(writeln!(
            out,
            "{}",
            config::file(&config::home()?).display()
        )?),
        Command::Config(Config::Hook { provider }) => {
            commands::hook_config::run(provider, cli.db.as_deref(), out)
        }
        Command::Ingest { provider, paths } => {
            commands::ingest::run(&mut open()?, provider, &paths, &config::home()?, out)
        }
        Command::Session(Session::List { provider, limit }) => {
            commands::list::run(&open_existing()?, provider, limit, out)
        }
        Command::Session(Session::Show {
            session_id,
            provider,
            json,
        }) => commands::show::run(&mut open_existing()?, &session_id, provider, json, out),
        Command::Session(Session::Files {
            session_id,
            provider,
            output,
        }) => commands::files::run(
            &mut open_existing()?,
            &session_id,
            provider,
            output.as_deref(),
            out,
        ),
        Command::Stats(Stats::Sessions { per }) => {
            commands::stats::sessions(&open_existing()?, per, out)
        }
        Command::Stats(Stats::Db) => commands::stats::database(&open_existing()?, out),
        Command::Archive(Archive::Export { older_than, output }) => {
            commands::archive::export(&open_existing()?, "now", &older_than, &output, out)
        }
        Command::Archive(Archive::Delete { older_than }) => {
            let stdin = std::io::stdin();
            let answer = stdin.is_terminal().then(|| stdin.lock());
            commands::archive::delete(&mut open_existing()?, "now", &older_than, answer, out)
        }
        Command::Version => Ok(writeln!(out, "{}", version::current())?),
    }
}
