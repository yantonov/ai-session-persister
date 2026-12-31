use std::io::{ErrorKind, Write};
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use super::{cell, show, write_table};
use crate::Result;
use crate::cli::Provider;
use crate::store::Store;

struct File {
    name: String,
    media_type: String,
    content: Vec<u8>,
    source: Option<String>,
}

/// A file as the harness embeds it in a message.
struct Embedded<'a> {
    media_type: &'a str,
    base64: &'a str,
    tool_call_id: Option<&'a str>,
}

/// Lists the files in the messages of a session and, with `output`, saves them there.
pub fn run(
    store: &mut Store,
    id: &str,
    provider: Option<Provider>,
    output: Option<&Path>,
    out: &mut dyn Write,
) -> Result<()> {
    let transaction = store.connection.transaction()?;
    let key = show::find(&transaction, id, provider)?;
    let mut files = Vec::new();
    let mut failed = 0;
    for file in find_files(&transaction, key)? {
        match file {
            Ok(file) => files.push(file),
            Err(error) => {
                eprintln!("error: {error}");
                failed += 1;
            }
        }
    }
    if let Some(directory) = output {
        std::fs::create_dir_all(directory)?;
        for file in &files {
            let path = directory.join(&file.name);
            save(&path, &file.content).map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    let mut rows = vec![
        ["FILE", "TYPE", "BYTES", "SOURCE"]
            .map(str::to_owned)
            .to_vec(),
    ];
    for file in files {
        rows.push(vec![
            file.name,
            cell(Some(file.media_type)),
            file.content.len().to_string(),
            cell(file.source),
        ]);
    }
    write_table(out, &rows, 4)?;
    match failed {
        0 => Ok(()),
        _ => Err(format!("failed to decode {failed} files").into()),
    }
}

/// A file that cannot be decoded is one failure among the results, so that the others are still
/// listed.
fn find_files(connection: &Connection, session: i64) -> Result<Vec<Result<File>>> {
    let mut statement = connection
        .prepare("SELECT line_no, raw FROM records WHERE session_id = ?1 ORDER BY line_no")?;
    let mut records = statement.query([session])?;
    let mut files = Vec::new();
    while let Some(record) = records.next()? {
        let line: i64 = record.get(0)?;
        let Ok(row) = serde_json::from_str::<Value>(record.get_ref(1)?.as_str()?) else {
            continue;
        };
        let mut embedded = Vec::new();
        collect(message_content(&row), None, &mut embedded);
        for (index, file) in embedded.into_iter().enumerate() {
            let source = match file.tool_call_id {
                Some(id) => path_in_call(connection, session, id)?,
                None => None,
            };
            let name = name(line, index + 1, source.as_deref(), file.media_type);
            files.push(match BASE64_STANDARD.decode(file.base64) {
                Ok(content) => Ok(File {
                    name,
                    media_type: file.media_type.to_owned(),
                    content,
                    source,
                }),
                Err(error) => Err(format!("{name}: {error}").into()),
            });
        }
    }
    Ok(files)
}

/// Harnesses repeat files in other records and fields, which would list them twice.
fn message_content(row: &Value) -> &Value {
    match row["type"].as_str() {
        Some("user" | "assistant" | "message") => &row["message"],
        Some("attachment") => &row["attachment"]["prompt"],
        Some("response_item") => &row["payload"],
        _ => &Value::Null,
    }
}

fn collect<'a>(value: &'a Value, tool_call_id: Option<&'a str>, found: &mut Vec<Embedded<'a>>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect(item, tool_call_id, found);
            }
        }
        Value::Object(fields) => {
            let tool_call_id = ["tool_use_id", "toolCallId", "call_id"]
                .iter()
                .find_map(|key| value[key].as_str())
                .or(tool_call_id);
            if let Some((media_type, base64)) = embedded(value) {
                found.push(Embedded {
                    media_type,
                    base64,
                    tool_call_id,
                });
            } else {
                for field in fields.values() {
                    collect(field, tool_call_id, found);
                }
            }
        }
        _ => {}
    }
}

fn embedded(block: &Value) -> Option<(&str, &str)> {
    let source = &block["source"];
    match block["type"].as_str()? {
        "image" | "document" if source["type"] == "base64" => {
            Some((source["media_type"].as_str()?, source["data"].as_str()?))
        }
        "image" => Some((block["mimeType"].as_str()?, block["data"].as_str()?)),
        "input_image" => block["image_url"]
            .as_str()?
            .strip_prefix("data:")?
            .split_once(";base64,"),
        _ => None,
    }
}

fn path_in_call(connection: &Connection, session: i64, id: &str) -> Result<Option<String>> {
    let arguments: Option<Option<String>> = connection
        .query_row(
            "SELECT text FROM events
             WHERE session_id = ?1 AND tool_call_id = ?2 AND kind = 'tool_call'",
            params![session, id],
            |row| row.get(0),
        )
        .optional()?;
    let arguments: Value = arguments
        .flatten()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    Ok(["file_path", "path"]
        .iter()
        .find_map(|key| arguments[key].as_str())
        .map(str::to_owned))
}

/// The type decides the extension: a page of a PDF is read as an image, for example.
fn name(line: i64, index: usize, source: Option<&str>, media_type: &str) -> String {
    let base = source.and_then(|path| path.rsplit(['/', '\\']).next());
    let stem = base.map(|base| base.rsplit_once('.').map_or(base, |(stem, _)| stem));
    let extension = match media_type.rsplit('/').next().unwrap_or_default() {
        "jpeg" => "jpg",
        "svg+xml" => "svg",
        other => other,
    };
    let stem = stem.map_or(String::new(), |stem| format!("-{}", safe(stem)));
    format!("{line}-{index}{stem}.{}", safe(extension))
}

fn safe(text: &str) -> String {
    text.chars()
        .map(|char| match char {
            '-' | '_' | '.' | ' ' => char,
            _ if char.is_alphanumeric() => char,
            _ => '_',
        })
        .collect()
}

/// Saving a session again is harmless, but a different file is never overwritten. Files can
/// contain secrets like the database, so only the user may read them.
fn save(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            if std::fs::read(path)? == content {
                Ok(())
            } else {
                Err(error)
            }
        }
        file => file?.write_all(content),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{Event, Kind, Session};
    use crate::store::testing::{TestStore, session};
    use serde_json::json;

    /// `abc` in base64.
    const DATA: &str = "YWJj";

    fn store(rows: &[Value], call_arguments: Value) -> TestStore {
        let mut store = TestStore::new();
        store.add(
            Provider::Claude,
            Session {
                records: rows.iter().map(Value::to_string).collect(),
                events: vec![Event {
                    line_no: 1,
                    kind: Kind::ToolCall,
                    tool_call_id: Some("c".into()),
                    text: Some(call_arguments.to_string()),
                    ..Event::default()
                }],
                ..session("a", "2026-01-01")
            },
        );
        store
    }

    fn names(rows: &[Value], call_arguments: Value) -> Vec<String> {
        let store = store(rows, call_arguments);
        find_files(&store.connection, 1)
            .unwrap()
            .into_iter()
            .map(|file| {
                let file = file.unwrap();
                assert_eq!(file.content, b"abc");
                file.name
            })
            .collect()
    }

    fn claude_block(kind: &str, media_type: &str) -> Value {
        json!({"type": kind, "source": {"type": "base64", "media_type": media_type, "data": DATA}})
    }

    fn claude_result() -> Value {
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "c", "content": [claude_block("image", "image/png")]}]},
            "toolUseResult": claude_block("image", "image/png")})
    }

    #[test]
    fn files_of_every_harness_are_found_once() {
        let rows = [
            claude_result(),
            json!({"type": "api-request-blob", "message": {"content": [claude_block("image", "image/png")]}}),
            json!({"type": "user", "message": {"content": [
                claude_block("image", "image/jpeg"),
                {"type": "text", "text": "Compare"},
                claude_block("document", "application/pdf")]}}),
            json!({"type": "attachment", "attachment": {"prompt": [claude_block("image", "image/png")]}}),
            json!({"type": "message", "message": {"role": "toolResult", "toolCallId": "c",
                "content": [{"type": "image", "mimeType": "image/webp", "data": DATA}]}}),
            json!({"type": "response_item", "payload": {"type": "message", "content": [
                {"type": "input_image", "image_url": format!("data:image/png;base64,{DATA}")},
                {"type": "input_image", "image_url": "https://example.com/a.png"}]}}),
        ];
        assert_eq!(
            names(&rows, json!({"path": "/work/shot.png"})),
            [
                "1-1-shot.png",
                "3-1.jpg",
                "3-2.pdf",
                "4-1.png",
                "5-1-shot.webp",
                "6-1.png"
            ]
        );
    }

    #[test]
    fn a_corrupt_file_does_not_hide_the_others() {
        let mut corrupt = claude_block("image", "image/png");
        corrupt["source"]["data"] = json!("@@");
        let good = claude_block("image", "image/png");
        let row = json!({"type": "user", "message": {"content": [corrupt, good]}});
        let directory = tempfile::tempdir().unwrap();
        let mut out = Vec::new();
        let result = run(
            &mut store(&[row], json!({})),
            "a",
            None,
            Some(directory.path()),
            &mut out,
        );
        assert_eq!(result.unwrap_err().to_string(), "failed to decode 1 files");
        let listed = String::from_utf8(out).unwrap();
        assert!(listed.contains("1-2.png"), "{listed}");
        assert!(!listed.contains("1-1.png"), "{listed}");
        let saved = std::fs::read(directory.path().join("1-2.png")).unwrap();
        assert_eq!(saved, b"abc");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn names_from_a_transcript_stay_in_the_directory() {
        for (path, expected) in [
            (r"C:\work\my shot.v2.png", "1-1-my shot.v2.png"),
            ("/work/..", "1-1-..png"),
            ("a:b*?.png", "1-1-a_b__.png"),
            ("/work/report.pdf", "1-1-report.png"),
        ] {
            let names = names(&[claude_result()], json!({"file_path": path}));
            assert_eq!(names, [expected], "{path}");
        }
        assert_eq!(name(1, 1, None, "image/../../x y"), "1-1.x y");
    }

    #[test]
    fn lists_without_writing_and_saves_on_request() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("new");
        let mut store = store(&[claude_result()], json!({"file_path": "/work/shot.png"}));
        let mut list = |output| {
            let mut out = Vec::new();
            run(&mut store, "a", None, output, &mut out)
                .map(|()| String::from_utf8(out).unwrap())
                .map_err(|error| error.to_string())
        };
        let listed = list(None).unwrap();
        assert_eq!(
            listed,
            "FILE          TYPE       BYTES  SOURCE\n\
             1-1-shot.png  image/png  3      /work/shot.png\n"
        );
        assert!(!output.exists());

        for _ in 0..2 {
            assert_eq!(list(Some(&output)).unwrap(), listed);
        }
        let saved = output.join("1-1-shot.png");
        assert_eq!(std::fs::read(&saved).unwrap(), b"abc");

        std::fs::write(&saved, "mine").unwrap();
        assert!(list(Some(&output)).unwrap_err().contains("1-1-shot.png"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"mine");
    }
}
