pub mod archive;
pub mod files;
pub mod hook;
pub mod hook_config;
pub mod ingest;
pub mod list;
pub mod show;
pub mod stats;

use std::io::Write;
use std::path::Path;

use crate::Result;
use crate::cli::Provider;
use crate::normalize;
use crate::store::Store;

/// Stores the current content of one transcript.
fn store_transcript(
    store: &mut Store,
    provider: Provider,
    transcript: &Path,
    home: &Path,
) -> Result<()> {
    let transcript = std::path::absolute(transcript)?;
    store
        .capture(provider, &transcript.display().to_string(), |connection| {
            normalize::read(provider, &transcript, connection, home)
        })
        .map_err(|error| format!("{}: {error}", transcript.display()).into())
}

/// One value on one line, without characters that would change the terminal.
fn cell(value: Option<String>) -> String {
    value.map_or("-".into(), |text| {
        text.chars()
            .map(|char| if char.is_control() { ' ' } else { char })
            .collect()
    })
}

/// Aligns the first `left` columns to the left and the others to the right.
fn write_table(out: &mut dyn Write, rows: &[Vec<String>], left: usize) -> Result<()> {
    let columns = rows.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            rows.iter()
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in rows {
        let cells: Vec<String> = row
            .iter()
            .zip(&widths)
            .enumerate()
            .map(|(column, (cell, &width))| {
                if column < left {
                    format!("{cell:<width$}")
                } else {
                    format!("{cell:>width$}")
                }
            })
            .collect();
        writeln!(out, "{}", cells.join("  ").trim_end())?;
    }
    Ok(())
}
