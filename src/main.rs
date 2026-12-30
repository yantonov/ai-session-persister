mod cli;
mod config;
mod store;

use std::process::ExitCode;

use clap::Parser;

use cli::Cli;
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
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    Store::open(&config::database(cli.db, &config::home()?)?)?;
    Err("not implemented".into())
}
