use std::collections::HashSet;

use serde_json::Value;

use super::{
    Event, Kind, Session, complete_lines, json_text, string, text_of, text_with_placeholders,
    title_from,
};
use crate::Result;

/// The model name Claude Code gives to messages it writes itself, such as API errors.
const NO_MODEL: &str = "<synthetic>";

pub fn parse(transcript: &[u8]) -> Result<Session> {
    let mut session = Session {
        records: complete_lines(transcript),
        ..Session::default()
    };
    let mut session_id = None;
    let mut agent_id = None;
    let mut first_message = None;
    let mut counted_responses = HashSet::new();

    for (index, line) in session.records.iter().enumerate() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let timestamp = string(&row, "timestamp");
        session.started_at = session.started_at.or_else(|| timestamp.clone());
        session.updated_at = timestamp.clone().or(session.updated_at);
        session.cwd = session.cwd.or_else(|| string(&row, "cwd"));
        session_id = session_id.or_else(|| string(&row, "sessionId"));
        agent_id = agent_id.or_else(|| string(&row, "agentId"));

        let base = Event {
            line_no: index + 1,
            timestamp,
            native_id: string(&row, "uuid"),
            native_parent_id: string(&row, "parentUuid"),
            ..Event::default()
        };
        match row["type"].as_str() {
            Some("ai-title") => session.title = string(&row, "aiTitle").or(session.title),
            Some("system") => session.events.extend(
                text_of(&row["content"]).map(|text| message(&base, "system".into(), Some(text))),
            ),
            Some("attachment") if is_queued_prompt(&row["attachment"]) => {
                let text = text_with_placeholders(&row["attachment"]["prompt"]);
                session.events.push(message(&base, "user".into(), text));
            }
            Some("user") if row["isCompactSummary"] == true => session.events.push(Event {
                kind: Kind::Checkpoint,
                text: text_of(&row["message"]["content"]),
                ..base
            }),
            Some("user") => {
                let content = &row["message"]["content"];
                if row["isMeta"] != true {
                    first_message = first_message.or_else(|| text_of(content));
                }
                let text = text_with_placeholders(content);
                if text.is_some() {
                    session.events.push(message(&base, "user".into(), text));
                }
                session.events.extend(tool_events(&base, content));
            }
            Some("assistant") => {
                let body = &row["message"];
                let model = string(body, "model").filter(|model| model != NO_MODEL);
                session.model = model.clone().or(session.model);
                // A response is written as several rows that repeat the same usage.
                let is_new = string(body, "id").is_none_or(|id| counted_responses.insert(id));
                let usage = Some(&body["usage"]).filter(|usage| is_new && usage.is_object());
                let text = text_of(&body["content"]);
                if text.is_some() || usage.is_some() {
                    session.events.push(Event {
                        model,
                        usage_json: usage.map(Value::to_string),
                        ..message(&base, "assistant".into(), text)
                    });
                }
                session.events.extend(tool_events(&base, &body["content"]));
            }
            _ => {}
        }
    }

    let session_id = session_id.ok_or("no sessionId in the transcript; check --provider")?;
    // Subagent files repeat the session id of their parent on every row.
    (session.external_id, session.parent_external_id) = match agent_id {
        Some(agent_id) => (agent_id, Some(session_id)),
        None => (session_id, None),
    };
    session.title = session
        .title
        .or_else(|| first_message.as_deref().and_then(title_from));
    Ok(session)
}

/// Claude Code also queues messages that no person wrote, such as task notifications.
fn is_queued_prompt(attachment: &Value) -> bool {
    attachment["type"] == "queued_command" && attachment["origin"]["kind"] == "human"
}

fn message(base: &Event, role: String, text: Option<String>) -> Event {
    Event {
        role: Some(role),
        text,
        ..base.clone()
    }
}

fn tool_events(base: &Event, content: &Value) -> Vec<Event> {
    let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
    blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            let base = Event {
                block_no: index + 1,
                ..base.clone()
            };
            match block["type"].as_str() {
                Some("tool_use") => Some(Event {
                    kind: Kind::ToolCall,
                    text: json_text(&block["input"]),
                    tool_call_id: string(block, "id"),
                    tool_name: string(block, "name"),
                    ..base
                }),
                Some("tool_result") => Some(Event {
                    kind: Kind::ToolResult,
                    text: text_with_placeholders(&block["content"]),
                    tool_call_id: string(block, "tool_use_id"),
                    is_error: block["is_error"].as_bool(),
                    ..base
                }),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_rows(rows: &[Value]) -> Session {
        let text: String = rows.iter().map(|row| format!("{row}\n")).collect();
        parse(text.as_bytes()).unwrap()
    }

    fn user(text: &str) -> Value {
        json!({"type": "user", "sessionId": "s", "message": {"role": "user", "content": text}})
    }

    #[test]
    fn messages_tool_calls_and_results() {
        let session = parse(include_bytes!("../../tests/fixtures/claude/session.jsonl")).unwrap();
        assert_eq!(session.external_id, "claude-1");
        assert_eq!(session.parent_external_id, None);
        assert_eq!(session.cwd.as_deref(), Some("/work"));
        assert_eq!(session.title.as_deref(), Some("Fix the build"));
        assert_eq!(session.model.as_deref(), Some("claude-test"));
        assert_eq!(
            session.started_at.as_deref(),
            Some("2026-01-01T10:00:00.000Z")
        );
        assert_eq!(
            session.updated_at.as_deref(),
            Some("2026-01-01T10:00:06.000Z")
        );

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
                (1, 0, "message", "Why does the build fail?"),
                (3, 0, "message", "I will check."),
                (4, 1, "tool_call", r#"{"command":"make","timeout":5}"#),
                (5, 1, "tool_result", "make: *** no rule"),
                (6, 0, "message", "The makefile has no rule."),
            ]
        );
        let call = &session.events[2];
        let result = &session.events[3];
        assert_eq!(call.tool_name.as_deref(), Some("Bash"));
        assert_eq!(call.tool_call_id, result.tool_call_id);
        assert_eq!(result.is_error, Some(true));
        assert_eq!(result.native_parent_id.as_deref(), Some("a2"));
    }

    #[test]
    fn usage_is_counted_once_per_response() {
        let row = |id: &str, content: Value| {
            json!({"type": "assistant", "sessionId": "s", "message":
                {"id": id, "content": content, "usage": {"output_tokens": 7}}})
        };
        let session = parse_rows(&[
            row("r1", json!([{"type": "thinking", "thinking": "hidden"}])),
            row("r1", json!([{"type": "text", "text": "answer"}])),
            row("r2", json!([{"type": "text", "text": "next"}])),
        ]);
        let usage: Vec<_> = session
            .events
            .iter()
            .map(|event| {
                (
                    event.line_no,
                    event.text.is_some(),
                    event.usage_json.is_some(),
                )
            })
            .collect();
        assert_eq!(usage, [(1, false, true), (2, true, false), (3, true, true)]);
    }

    #[test]
    fn subagent_is_not_its_parent() {
        let mut row = user("Search the code");
        row["agentId"] = json!("agent-7");
        let session = parse_rows(&[row]);
        assert_eq!(session.external_id, "agent-7");
        assert_eq!(session.parent_external_id.as_deref(), Some("s"));
    }

    #[test]
    fn replayed_and_unknown_records_have_no_events() {
        let session = parse_rows(&[
            user("hello"),
            json!({"type": "api-request-blob", "message": {"role": "user", "content": "hello"}}),
            json!({"type": "from-the-future", "message": {"role": "user", "content": "x"}}),
        ]);
        assert_eq!(session.records.len(), 3);
        assert_eq!(session.events.len(), 1);
    }

    #[test]
    fn invalid_line_is_kept_without_event() {
        let text = format!("{}\nnot json\n", user("hello"));
        let session = parse(text.as_bytes()).unwrap();
        assert_eq!(session.records[1], "not json");
        assert_eq!(session.events.len(), 1);
    }

    #[test]
    fn compaction_summary_is_a_checkpoint_and_no_title() {
        let mut summary = user("Summary so far");
        summary["isCompactSummary"] = json!(true);
        let session = parse_rows(&[summary, user("Continue")]);
        assert_eq!(session.events[0].kind, Kind::Checkpoint);
        assert_eq!(session.title.as_deref(), Some("Continue"));
    }

    #[test]
    fn last_ai_title_wins_over_the_first_message() {
        let title = |text: &str| json!({"type": "ai-title", "aiTitle": text});
        let session = parse_rows(&[user("hello"), title("Old"), title("New")]);
        assert_eq!(session.title.as_deref(), Some("New"));
    }

    #[test]
    fn injected_messages_are_no_title() {
        let mut injected = user("Caveat: generated");
        injected["isMeta"] = json!(true);
        let session = parse_rows(&[injected, user("Real question")]);
        assert_eq!(session.title.as_deref(), Some("Real question"));
    }

    #[test]
    fn prompt_typed_while_the_model_works_is_a_user_message() {
        let queued = |kind: &str, text: &str| {
            json!({"type": "attachment", "sessionId": "s", "uuid": "u", "attachment":
                {"type": "queued_command", "prompt": text, "origin": {"kind": kind}}})
        };
        let session = parse_rows(&[
            user("Start"),
            queued("human", "Also fix the test"),
            queued("task-notification", "Task finished"),
            json!({"type": "attachment", "attachment": {"type": "environment"}}),
        ]);
        assert_eq!(session.records.len(), 4);
        assert_eq!(session.events.len(), 2);
        let event = &session.events[1];
        assert_eq!(event.line_no, 2);
        assert_eq!(event.kind, Kind::Message);
        assert_eq!(event.role.as_deref(), Some("user"));
        assert_eq!(event.text.as_deref(), Some("Also fix the test"));
        assert_eq!(event.native_id.as_deref(), Some("u"));
    }

    #[test]
    fn result_blocks_without_text_have_a_placeholder() {
        let image = json!({"type": "image", "source":
            {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}});
        let tool = json!({"type": "tool_reference", "tool_name": "Monitor"});
        let text = json!({"type": "text", "text": "caption"});
        for (content, expected) in [
            (json!([image]), Some("[image: image/png]")),
            (json!([text, image]), Some("caption\n[image: image/png]")),
            (json!([tool]), Some("[tool_reference: Monitor]")),
            (json!([{"type": "from-the-future"}]), None),
            (json!("plain"), Some("plain")),
        ] {
            let session = parse_rows(&[json!({"type": "user", "sessionId": "s", "message":
                {"content": [{"type": "tool_result", "tool_use_id": "c", "content": content}]}})]);
            assert_eq!(session.events[0].text.as_deref(), expected, "{content}");
        }
    }

    #[test]
    fn prompt_with_only_a_file_is_a_message_and_no_title() {
        let block = |kind: &str, media_type: &str| {
            json!([{"type": kind, "source":
                {"type": "base64", "media_type": media_type, "data": "YWJj"}}])
        };
        let prompt = |content: Value| json!({"type": "user", "sessionId": "s", "message": {"content": content}});
        let session = parse_rows(&[
            prompt(block("image", "image/png")),
            prompt(block("document", "application/pdf")),
            json!({"type": "attachment", "attachment": {"type": "queued_command",
                "prompt": block("image", "image/jpeg"), "origin": {"kind": "human"}}}),
            user("What is this?"),
        ]);
        let texts: Vec<_> = session
            .events
            .iter()
            .map(|event| event.text.as_deref().unwrap())
            .collect();
        assert_eq!(
            texts,
            [
                "[image: image/png]",
                "[document: application/pdf]",
                "[image: image/jpeg]",
                "What is this?"
            ]
        );
        assert_eq!(session.title.as_deref(), Some("What is this?"));
    }

    #[test]
    fn synthetic_messages_do_not_change_the_model() {
        let row = |model: &str| {
            json!({"type": "assistant", "sessionId": "s",
                "message": {"model": model, "content": [{"type": "text", "text": "x"}]}})
        };
        let session = parse_rows(&[row("claude-test"), row(NO_MODEL)]);
        assert_eq!(session.model.as_deref(), Some("claude-test"));
    }

    #[test]
    fn transcript_without_session_id_is_an_error() {
        assert!(parse(b"{\"type\":\"mode\"}\n").is_err());
    }
}
