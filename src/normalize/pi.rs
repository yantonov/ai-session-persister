use std::io::{BufRead, BufReader};
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::{
    Event, Kind, Session, complete_lines, json_text, string, text_of, text_with_placeholders,
    title_from,
};
use crate::Result;

pub fn parse(transcript: &[u8], connection: &Connection) -> Result<Session> {
    let mut session = Session {
        records: complete_lines(transcript),
        ..Session::default()
    };
    let mut id = None;
    let mut first_message = None;

    for (index, line) in session.records.iter().enumerate() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let timestamp = string(&row, "timestamp");
        session.started_at = session.started_at.or_else(|| timestamp.clone());
        session.updated_at = timestamp.clone().or(session.updated_at);

        let base = Event {
            line_no: index + 1,
            timestamp,
            native_id: string(&row, "id"),
            native_parent_id: string(&row, "parentId"),
            ..Event::default()
        };
        match row["type"].as_str() {
            Some("session") if id.is_none() => {
                id = string(&row, "id");
                session.cwd = string(&row, "cwd");
                if let Some(path) = row["parentSession"].as_str() {
                    session.parent_external_id = match parent_id(connection, path)? {
                        None => stored_parent_id(connection, line)?,
                        found => found,
                    };
                }
            }
            Some("session_info") => session.title = string(&row, "name").or(session.title),
            Some("compaction" | "branch_summary") => session.events.push(Event {
                kind: Kind::Checkpoint,
                text: string(&row, "summary"),
                ..base
            }),
            Some("message") => {
                let message = &row["message"];
                if message["role"] == "user" {
                    first_message = first_message.or_else(|| text_of(&message["content"]));
                }
                session.model = string(message, "model").or(session.model);
                session.events.extend(message_events(&base, message));
            }
            _ => {}
        }
    }

    session.external_id =
        id.ok_or("no session header with an id in the transcript; check --provider")?;
    session.title = session
        .title
        .or_else(|| first_message.as_deref().and_then(title_from));
    Ok(session)
}

fn message_events(base: &Event, message: &Value) -> Vec<Event> {
    let content = &message["content"];
    let text = text_with_placeholders(content);
    if message["role"] == "toolResult" {
        return vec![Event {
            kind: Kind::ToolResult,
            text,
            tool_call_id: string(message, "toolCallId"),
            tool_name: string(message, "toolName"),
            is_error: message["isError"].as_bool(),
            ..base.clone()
        }];
    }
    let mut events = Vec::new();
    let usage = Some(&message["usage"]).filter(|usage| usage.is_object());
    if text.is_some() || usage.is_some() {
        events.push(Event {
            role: string(message, "role"),
            text,
            model: string(message, "model"),
            usage_json: usage.map(Value::to_string),
            ..base.clone()
        });
    }
    let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
    for (index, block) in blocks.iter().enumerate() {
        if block["type"] == "toolCall" {
            events.push(Event {
                block_no: index + 1,
                kind: Kind::ToolCall,
                text: json_text(&block["arguments"]),
                tool_call_id: string(block, "id"),
                tool_name: string(block, "name"),
                ..base.clone()
            });
        }
    }
    events
}

/// Pi names the parent by its file. The file may be gone while the session is still stored.
fn parent_id(connection: &Connection, path: &str) -> Result<Option<String>> {
    let path = std::path::absolute(path)?;
    let stored = connection
        .query_row(
            "SELECT external_id FROM sessions WHERE provider = 'pi' AND source_path = ?1",
            [path.display().to_string()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(stored.or_else(|| id_in_header(&path)))
}

/// The parent found by an earlier capture. The whole header has to match, because another session
/// can have the same custom id.
fn stored_parent_id(connection: &Connection, header: &str) -> Result<Option<String>> {
    let stored = connection
        .query_row(
            "SELECT parent_external_id FROM sessions JOIN records ON session_id = sessions.id
             WHERE provider = 'pi' AND external_id = ?1 ->> 'id' AND raw = ?1",
            [header],
            |row| row.get(0),
        )
        .optional()?;
    Ok(stored.flatten())
}

fn id_in_header(path: &Path) -> Option<String> {
    let mut line = String::new();
    BufReader::new(std::fs::File::open(path).ok()?)
        .read_line(&mut line)
        .ok()?;
    string(&serde_json::from_str(&line).ok()?, "id")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Provider;
    use crate::store::testing::{TestStore, session};
    use serde_json::json;

    fn parse_rows(rows: &[Value]) -> Session {
        parse_with(&TestStore::new(), json!({}), rows)
    }

    fn parse_with(store: &TestStore, header: Value, rows: &[Value]) -> Session {
        let mut start = json!({"type": "session", "id": "pi-2", "cwd": "/work"});
        start
            .as_object_mut()
            .unwrap()
            .extend(header.as_object().unwrap().clone());
        let text: String = std::iter::once(&start)
            .chain(rows)
            .map(|row| format!("{row}\n"))
            .collect();
        parse(text.as_bytes(), &store.connection).unwrap()
    }

    fn user(text: &str) -> Value {
        json!({"type": "message", "message":
            {"role": "user", "content": [{"type": "text", "text": text}]}})
    }

    #[test]
    fn messages_tool_calls_and_results() {
        let transcript = include_bytes!("../../tests/fixtures/pi/session.jsonl");
        let session = parse(transcript, &TestStore::new().connection).unwrap();
        assert_eq!(session.external_id, "pi-1");
        assert_eq!(session.cwd.as_deref(), Some("/work"));
        assert_eq!(session.title.as_deref(), Some("List the files"));
        assert_eq!(session.model.as_deref(), Some("pi-test"));
        let events: Vec<_> = session
            .events
            .iter()
            .map(|event| {
                (
                    event.line_no,
                    event.block_no,
                    event.kind.name(),
                    event.text.as_deref().unwrap_or("-"),
                )
            })
            .collect();
        assert_eq!(
            events,
            [
                (2, 0, "message", "List the files"),
                (3, 0, "message", "Listing."),
                (3, 2, "tool_call", r#"{"command":"ls"}"#),
                (4, 0, "tool_result", "a.txt\nb.txt"),
                (5, 0, "checkpoint", "Files were listed"),
                (6, 0, "checkpoint", "Other branch"),
            ]
        );
        let result = &session.events[3];
        assert_eq!(result.tool_call_id, session.events[2].tool_call_id);
        assert_eq!(result.is_error, Some(false));
        assert_eq!(result.tool_name.as_deref(), Some("bash"));
        assert!(session.events[1].usage_json.is_some());
        assert_eq!(session.events[5].native_parent_id.as_deref(), Some("e1"));
    }

    #[test]
    fn images_have_a_placeholder_and_are_no_title() {
        let image = json!([{"type": "image", "mimeType": "image/png", "data": "YWJj"}]);
        let session = parse_rows(&[
            json!({"type": "message", "message": {"role": "user", "content": image}}),
            json!({"type": "message", "message":
                {"role": "toolResult", "toolCallId": "c", "content": image}}),
            user("What is this?"),
        ]);
        assert_eq!(session.events.len(), 3);
        for event in &session.events[..2] {
            assert_eq!(event.text.as_deref(), Some("[image: image/png]"));
        }
        assert_eq!(session.title.as_deref(), Some("What is this?"));
    }

    #[test]
    fn last_name_wins_over_the_first_message() {
        let name = |name: &str| json!({"type": "session_info", "name": name});
        let session = parse_rows(&[user("hello"), name("Old"), name("New")]);
        assert_eq!(session.title.as_deref(), Some("New"));
    }

    #[test]
    fn parent_is_found_in_the_database_without_its_file() {
        let path = std::path::absolute("gone.jsonl").unwrap();
        let path = path.to_str().unwrap();
        let mut store = TestStore::new();
        store
            .capture(Provider::Pi, path, |_| Ok(session("stored", "2026-01-01")))
            .unwrap();
        let session = parse_with(&store, json!({"parentSession": path}), &[]);
        assert_eq!(session.parent_external_id.as_deref(), Some("stored"));
    }

    #[test]
    fn known_parent_is_kept_when_its_path_no_longer_leads_to_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("parent.jsonl");
        std::fs::write(&path, "{\"type\":\"session\",\"id\":\"in-file\"}\n").unwrap();
        let header = json!({"parentSession": path});
        let mut store = TestStore::new();
        let child = parse_with(&store, header.clone(), &[]);
        store.add(Provider::Pi, child);
        std::fs::remove_file(&path).unwrap();

        let child = parse_with(&store, header, &[user("more")]);
        assert_eq!(child.parent_external_id.as_deref(), Some("in-file"));
        let same_id_other_parent = json!({"parentSession": directory.path().join("other.jsonl")});
        let other = parse_with(&store, same_id_other_parent, &[]);
        assert_eq!(other.parent_external_id, None);
    }

    #[test]
    fn parent_is_found_in_its_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("parent.jsonl");
        std::fs::write(&path, "{\"type\":\"session\",\"id\":\"in-file\"}\n").unwrap();
        let session = parse_with(&TestStore::new(), json!({"parentSession": path}), &[]);
        assert_eq!(session.parent_external_id.as_deref(), Some("in-file"));
    }

    #[test]
    fn missing_parent_is_left_empty() {
        let header = json!({"parentSession": "/nowhere/gone.jsonl"});
        let session = parse_with(&TestStore::new(), header, &[]);
        assert_eq!(session.parent_external_id, None);
    }

    #[test]
    fn transcript_without_header_is_an_error() {
        assert!(parse(b"{}\n", &TestStore::new().connection).is_err());
    }
}
