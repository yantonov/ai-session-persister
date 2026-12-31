use serde_json::Value;

use super::{
    Event, Kind, Session, complete_lines, json_text, string, text_of, text_with_placeholders,
    title_from,
};
use crate::Result;

/// `index` is the content of `session_index.jsonl`, the only place with thread names.
pub fn parse(transcript: &[u8], index: Option<&str>) -> Result<Session> {
    let mut session = Session {
        records: complete_lines(transcript),
        ..Session::default()
    };
    let mut id = None;
    let mut first_message = None;
    let mut last_total = Value::Null;

    for (line, record) in session.records.iter().enumerate() {
        let Ok(row) = serde_json::from_str::<Value>(record) else {
            continue;
        };
        let payload = &row["payload"];
        let timestamp = string(&row, "timestamp");
        session.started_at = session.started_at.or_else(|| timestamp.clone());
        session.updated_at = timestamp.clone().or(session.updated_at);

        let base = Event {
            line_no: line + 1,
            timestamp,
            native_id: string(payload, "id"),
            ..Event::default()
        };
        match (row["type"].as_str(), payload["type"].as_str()) {
            (Some("session_meta"), _) if id.is_none() => {
                // `session_id` is the id of the parent in some subagent threads.
                id = string(payload, "id");
                session.parent_external_id = string(payload, "parent_thread_id");
                session.cwd = string(payload, "cwd");
            }
            (Some("turn_context"), _) => {
                session.model = string(payload, "model").or(session.model);
            }
            (Some("compacted"), _) => session.events.push(Event {
                kind: Kind::Checkpoint,
                text: string(payload, "message"),
                ..base
            }),
            (Some("event_msg"), Some("item_completed"))
                if payload["item"]["type"] == "UserMessage" =>
            {
                first_message = first_message.or_else(|| text_of(&payload["item"]["content"]));
            }
            (Some("event_msg"), Some("token_count")) => {
                let info = &payload["info"];
                // The same counts are sometimes reported again without a new response.
                if info["last_token_usage"].is_object() && info["total_token_usage"] != last_total {
                    last_total = info["total_token_usage"].clone();
                    session.events.push(Event {
                        role: Some("assistant".into()),
                        model: session.model.clone(),
                        usage_json: Some(info["last_token_usage"].to_string()),
                        ..base
                    });
                }
            }
            (Some("response_item"), Some(kind)) => {
                session
                    .events
                    .extend(response_item(base, kind, payload, &session.model));
            }
            _ => {}
        }
    }

    session.external_id =
        id.ok_or("no session_meta with an id in the transcript; check --provider")?;
    session.title = index
        .and_then(|index| thread_name(index, &session.external_id))
        .or_else(|| first_message.as_deref().and_then(title_from));
    Ok(session)
}

fn response_item(
    base: Event,
    kind: &str,
    payload: &Value,
    model: &Option<String>,
) -> Option<Event> {
    if kind == "message" {
        let role = string(payload, "role");
        return Some(Event {
            text: Some(text_with_placeholders(&payload["content"])?),
            model: model
                .clone()
                .filter(|_| role.as_deref() == Some("assistant")),
            role,
            ..base
        });
    }
    let base = Event {
        tool_call_id: string(payload, "call_id"),
        ..base
    };
    if let Some(tool) = kind.strip_suffix("_call") {
        let arguments = ["arguments", "input", "action"];
        return Some(Event {
            kind: Kind::ToolCall,
            text: arguments.iter().find_map(|key| json_text(&payload[key])),
            tool_name: Some(string(payload, "name").unwrap_or(tool.to_owned())),
            ..base
        });
    }
    if kind.ends_with("_output") {
        return Some(Event {
            kind: Kind::ToolResult,
            text: text_with_placeholders(&payload["output"])
                .or_else(|| json_text(&payload["tools"])),
            ..base
        });
    }
    None
}

/// An id can appear several times; the last line is current.
fn thread_name(index: &str, id: &str) -> Option<String> {
    index
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|entry| entry["id"] == id)
        .and_then(|entry| string(&entry, "thread_name"))
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SESSION: &[u8] = include_bytes!("../../tests/fixtures/codex/session.jsonl");

    fn parse_rows(rows: &[Value]) -> Session {
        let meta = json!({"type": "session_meta", "payload": {"id": "thread"}});
        let text: String = std::iter::once(&meta)
            .chain(rows)
            .map(|row| format!("{row}\n"))
            .collect();
        parse(text.as_bytes(), None).unwrap()
    }

    fn item(payload: Value) -> Value {
        json!({"type": "response_item", "payload": payload})
    }

    #[test]
    fn messages_and_both_kinds_of_tool_call() {
        let session = parse(SESSION, None).unwrap();
        assert_eq!(session.external_id, "codex-1");
        assert_eq!(session.cwd.as_deref(), Some("/work"));
        assert_eq!(session.model.as_deref(), Some("gpt-test"));
        let events: Vec<_> = session
            .events
            .iter()
            .map(|event| {
                (
                    event.line_no,
                    event.kind.name(),
                    event.tool_name.as_deref().unwrap_or("-"),
                    event.text.as_deref().unwrap_or("-"),
                )
            })
            .collect();
        assert_eq!(
            events,
            [
                (3, "message", "-", "injected context"),
                (4, "message", "-", "Fix the test"),
                (6, "tool_call", "shell", r#"{"cmd":"make"}"#),
                (7, "tool_result", "-", "failed"),
                (8, "tool_call", "apply_patch", "*** Begin Patch"),
                (9, "tool_result", "-", "done"),
                (10, "message", "-", "Fixed."),
                (11, "message", "-", "-"),
            ]
        );
        assert_eq!(session.events[2].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(session.events[3].tool_call_id.as_deref(), Some("c1"));
        assert_eq!(session.events[6].model.as_deref(), Some("gpt-test"));
        assert_eq!(session.events[1].model, None);
    }

    #[test]
    fn repeated_token_counts_are_counted_once() {
        let count = |total: u32, last: u32| {
            json!({"type": "event_msg", "payload": {"type": "token_count", "info":
                {"total_token_usage": {"t": total}, "last_token_usage": {"t": last}}}})
        };
        let empty = json!({"type": "event_msg", "payload": {"type": "token_count", "info": null}});
        let session = parse_rows(&[empty, count(5, 5), count(5, 5), count(9, 4)]);
        let usage: Vec<_> = session
            .events
            .iter()
            .map(|event| event.usage_json.as_deref().unwrap())
            .collect();
        assert_eq!(usage, [r#"{"t":5}"#, r#"{"t":4}"#]);
    }

    #[test]
    fn subagent_is_not_its_parent() {
        let meta = json!({"type": "session_meta", "payload":
            {"id": "child", "session_id": "parent", "parent_thread_id": "parent"}});
        let session = parse(format!("{meta}\n").as_bytes(), None).unwrap();
        assert_eq!(session.external_id, "child");
        assert_eq!(session.parent_external_id.as_deref(), Some("parent"));
    }

    #[test]
    fn calls_without_id_or_name() {
        let session = parse_rows(&[
            item(json!({"type": "web_search_call", "action": {"query": "x"}})),
            item(json!({"type": "tool_search_output", "call_id": "c", "tools": []})),
            item(json!({"type": "reasoning", "encrypted_content": "x"})),
        ]);
        assert_eq!(session.events.len(), 2);
        assert_eq!(session.events[0].tool_name.as_deref(), Some("web_search"));
        assert_eq!(session.events[0].text.as_deref(), Some(r#"{"query":"x"}"#));
        assert_eq!(session.events[1].text.as_deref(), Some("[]"));
    }

    #[test]
    fn images_have_a_placeholder() {
        let image = json!({"type": "input_image", "image_url": "data:image/png;base64,YWJj"});
        let link = json!({"type": "input_image", "image_url": "https://example.com/a.png"});
        let session = parse_rows(&[
            item(json!({"type": "message", "role": "user", "content": [image]})),
            item(json!({"type": "function_call_output", "call_id": "c", "output": [image, link]})),
        ]);
        let texts: Vec<_> = session
            .events
            .iter()
            .map(|event| event.text.as_deref().unwrap())
            .collect();
        assert_eq!(
            texts,
            ["[image: image/png]", "[image: image/png]\n[image: unknown]"]
        );
    }

    #[test]
    fn compaction_is_a_checkpoint() {
        let session = parse_rows(&[json!({"type": "compacted", "payload": {"message": "so far"}})]);
        assert_eq!(session.events[0].kind, Kind::Checkpoint);
        assert_eq!(session.events[0].text.as_deref(), Some("so far"));
    }

    #[test]
    fn last_thread_name_in_the_index_is_the_title() {
        let index = "{\"id\":\"codex-1\",\"thread_name\":\"Old\"}\n\
                     {\"id\":\"codex-1\",\"thread_name\":\"New\"}\n\
                     {\"id\":\"other\",\"thread_name\":\"Other\"}\nbroken\n";
        let title = |index| parse(SESSION, index).unwrap().title.unwrap();
        assert_eq!(title(Some(index)), "New");
        assert_eq!(title(Some("")), "Fix the test");
        assert_eq!(title(None), "Fix the test");
    }

    #[test]
    fn transcript_without_session_meta_is_an_error() {
        assert!(parse(b"{}\n", None).is_err());
    }
}
