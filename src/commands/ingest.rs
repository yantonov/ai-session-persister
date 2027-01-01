use std::io::Write;
use std::path::{Path, PathBuf};

use super::store_transcript;
use crate::Result;
use crate::cli::Provider;
use crate::store::Store;

pub fn run(
    store: &mut Store,
    provider: Provider,
    paths: &[PathBuf],
    home: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    let mut stored = 0;
    let mut failed = 0;
    for path in paths {
        for transcript in transcripts(path) {
            let result = transcript.and_then(|file| store_transcript(store, provider, &file, home));
            match result {
                Ok(()) => stored += 1,
                Err(error) => {
                    eprintln!("error: {error}");
                    failed += 1;
                }
            }
        }
    }
    writeln!(out, "stored {stored} transcripts")?;
    match failed {
        0 => Ok(()),
        _ => Err(format!("failed to store {failed} transcripts").into()),
    }
}

/// A file as it is, or all `*.jsonl` files below a directory. A directory that cannot be read
/// is one failure among the results, so that the others are still imported.
fn transcripts(path: &Path) -> Vec<Result<PathBuf>> {
    if !path.is_dir() {
        return vec![Ok(path.to_owned())];
    }
    let entries =
        match std::fs::read_dir(path).and_then(Iterator::collect::<std::io::Result<Vec<_>>>) {
            Ok(entries) => entries,
            Err(error) => return vec![Err(format!("{}: {error}", path.display()).into())],
        };
    let mut entries: Vec<_> = entries
        .into_iter()
        .map(|entry| (entry.path(), entry.file_type()))
        .collect();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));
    entries
        .into_iter()
        .flat_map(|(path, kind)| entry_transcripts(path, kind))
        .collect()
}

fn entry_transcripts(
    path: PathBuf,
    kind: std::io::Result<std::fs::FileType>,
) -> Vec<Result<PathBuf>> {
    match kind {
        Err(error) => vec![Err(format!("{}: {error}", path.display()).into())],
        Ok(kind) if kind.is_dir() => transcripts(&path),
        Ok(_) if path.extension().is_some_and(|ext| ext == "jsonl") => vec![Ok(path)],
        Ok(_) => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_type_failure_reports_the_entry_path() {
        let kind = Err(std::io::Error::other("cannot read file type"));
        let found = entry_transcripts("in/session.jsonl".into(), kind);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].as_ref().unwrap_err().to_string(),
            "in/session.jsonl: cannot read file type"
        );
    }

    #[test]
    fn directories_are_searched_recursively_for_jsonl() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("b/c")).unwrap();
        for name in ["a.jsonl", "a.meta.json", "b/b.jsonl", "b/c/c.jsonl"] {
            std::fs::write(root.path().join(name), "").unwrap();
        }
        let found: Vec<_> = transcripts(root.path())
            .into_iter()
            .map(|path| path.unwrap().file_name().unwrap().to_owned())
            .collect();
        assert_eq!(found, ["a.jsonl", "b.jsonl", "c.jsonl"]);
    }

    #[test]
    fn a_named_file_is_taken_whatever_its_extension() {
        let found = transcripts(Path::new("session.txt"));
        assert_eq!(found[0].as_ref().unwrap(), Path::new("session.txt"));
    }
}
