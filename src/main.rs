mod cli;
mod commands;
mod config;
mod normalize;
mod store;

use std::io::{BufWriter, ErrorKind, Write};
use std::process::ExitCode;

use clap::Parser;

use cli::{Archive, Cli, Command, Stats};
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

/// The reader stopped early, as in `list | head`.
fn is_closed_pipe(error: &(dyn std::error::Error + 'static)) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == ErrorKind::BrokenPipe)
}

fn run(cli: Cli, out: &mut dyn Write) -> Result<()> {
    if let Command::HookConfig { provider } = cli.command {
        return commands::hook_config::run(provider, cli.db.as_deref(), out);
    }
    let home = config::home()?;
    let database = config::database(cli.db, &home)?;
    let open = || Store::open(&database);
    match cli.command {
        Command::Hook { provider } => {
            let payload = std::io::read_to_string(std::io::stdin())?;
            commands::hook::run(open, provider, &payload, &home, out)
        }
        Command::Ingest { provider, paths } => {
            commands::ingest::run(&mut open()?, provider, &paths, &home, out)
        }
        Command::List { provider, limit } => commands::list::run(&open()?, provider, limit, out),
        Command::Show {
            session_id,
            provider,
            json,
        } => commands::show::run(&mut open()?, &session_id, provider, json, out),
        Command::Stats(Stats::Sessions { per }) => commands::stats::sessions(&open()?, per, out),
        Command::Stats(Stats::Db) => commands::stats::database(&open()?, out),
        Command::Archive(Archive::Export { older_than, output }) => {
            commands::archive::export(&open()?, "now", &older_than, &output, out)
        }
        _ => Err("not implemented".into()),
    }
}
