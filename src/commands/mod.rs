pub mod ingest;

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
