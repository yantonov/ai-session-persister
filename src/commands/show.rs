use std::io::Write;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::Result;
use crate::cli::Provider;
use crate::store::Store;

const SHORT_LENGTH: usize = 500;

pub fn run(
    store: &mut Store,
    id: &str,
    provider: Option<Provider>,
    as_json: bool,
    out: &mut dyn Write,
) -> Result<()> {
    // One transaction, so that a hook cannot replace the session between the queries.
    let transaction = store.connection.transaction()?;
    let key = find(&transaction, id, provider)?;
    let session = rows(&transaction, "SELECT * FROM sessions WHERE id = ?1", key)?.remove(0);
    let events = rows(
        &transaction,
        "SELECT * FROM events WHERE session_id = ?1 ORDER BY line_no, block_no",
        key,
    )?;
    if as_json {
        let document = json!({"session": session, "events": events});
        serde_json::to_writer_pretty(&mut *out, &document).map_err(std::io::Error::from)?;
        return Ok(writeln!(out)?);
    }
    write_header(out, &session)?;
    for event in &events {
        write_event(out, event)?;
    }
    Ok(())
}

/// An exact id wins over ids that start with it.
pub(super) fn find(connection: &Connection, id: &str, provider: Option<Provider>) -> Result<i64> {
    let provider = provider.map(Provider::name);
    for condition in [
        "external_id = ?1",
        "substr(external_id, 1, length(?1)) = ?1",
    ] {
        let mut statement = connection.prepare(&format!(
            "SELECT id, provider || '  ' || external_id FROM sessions
             WHERE {condition} AND (?2 IS NULL OR provider = ?2) ORDER BY 2"
        ))?;
        let found = statement
            .query_map(params![id, provider], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
        match found.as_slice() {
            [] => {}
            [(key, _)] => return Ok(*key),
            several => {
                let names: Vec<&str> = several.iter().map(|(_, name)| name.as_str()).collect();
                return Err(
                    format!("several sessions match {id}:\n  {}", names.join("\n  ")).into(),
                );
            }
        }
    }
    Err(format!("no session matches {id}").into())
}

fn rows(connection: &Connection, sql: &str, key: i64) -> Result<Vec<Value>> {
    let mut statement = connection.prepare(sql)?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let mut rows = statement.query([key])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let mut object = Map::new();
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(number) => json!(number),
                ValueRef::Real(number) => json!(number),
                ValueRef::Text(text) | ValueRef::Blob(text) => {
                    json!(String::from_utf8_lossy(text))
                }
            };
            object.insert(name.clone(), value);
        }
        result.push(Value::Object(object));
    }
    Ok(result)
}

fn write_header(out: &mut dyn Write, session: &Value) -> Result<()> {
    for (label, column) in [
        ("provider", "provider"),
        ("session id", "external_id"),
        ("parent", "parent_external_id"),
        ("title", "title"),
        ("directory", "cwd"),
        ("model", "model"),
        ("started", "started_at"),
        ("updated", "updated_at"),
    ] {
        if let Some(value) = session[column].as_str() {
            writeln!(out, "{label:<12}{}", printable(value))?;
        }
    }
    Ok(())
}

fn write_event(out: &mut dyn Write, event: &Value) -> Result<()> {
    let column = |name: &str| event[name].as_str().unwrap_or("-");
    let is_tool = column("kind").starts_with("tool_");
    // Events without text only carry token usage.
    if event["text"].is_null() && !is_tool {
        return Ok(());
    }
    let heading = match column("kind") {
        "message" => column("role").to_owned(),
        "tool_call" => format!("call {}", column("tool_name")),
        "tool_result" if event["is_error"] == 1 => "result (error)".to_owned(),
        "tool_result" => "result".to_owned(),
        kind => kind.to_owned(),
    };
    writeln!(out, "\n[{}] {heading}", column("timestamp"))?;
    let text = printable(event["text"].as_str().unwrap_or(""));
    let text = if is_tool { shortened(&text) } else { text };
    if !text.is_empty() {
        writeln!(out, "{}", text.trim_end())?;
    }
    Ok(())
}

/// Tool output can hold escape sequences that would change the terminal.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|char| !char.is_control() || matches!(char, '\n' | '\t'))
        .collect()
}

fn shortened(text: &str) -> String {
    let length = text.chars().count();
    if length <= SHORT_LENGTH {
        return text.to_owned();
    }
    let start: String = text.chars().take(SHORT_LENGTH).collect();
    format!("{start}\n... {} more characters", length - SHORT_LENGTH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{Event, Kind, Session};
    use crate::store::testing::{TestStore, session};

    fn show(store: &mut Store, id: &str, provider: Option<Provider>, json: bool) -> Result<String> {
        let mut out = Vec::new();
        run(store, id, provider, json, &mut out)?;
        Ok(String::from_utf8(out)?)
    }

    fn store_with_ids(ids: &[(Provider, &str)]) -> TestStore {
        let mut store = TestStore::new();
        for (provider, id) in ids {
            store.add(*provider, session(id, "2026-01-01"));
        }
        store
    }

    #[test]
    fn exact_id_wins_over_a_longer_one() {
        let mut store = store_with_ids(&[(Provider::Pi, "run"), (Provider::Pi, "run-2")]);
        let text = show(&mut store, "run", None, false).unwrap();
        assert!(text.contains("session id  run\n"), "{text}");
    }

    #[test]
    fn unique_prefix_is_enough() {
        let mut store = store_with_ids(&[(Provider::Pi, "abc-1"), (Provider::Pi, "xyz-1")]);
        let text = show(&mut store, "ab", None, false).unwrap();
        assert!(text.contains("abc-1"), "{text}");
        assert!(show(&mut store, "bc", None, false).is_err());
        assert!(show(&mut store, "%", None, false).is_err());
    }

    #[test]
    fn several_matches_are_listed() {
        let mut store = store_with_ids(&[(Provider::Pi, "run-1"), (Provider::Codex, "run-2")]);
        let error = show(&mut store, "run", None, false)
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            "several sessions match run:\n  codex  run-2\n  pi  run-1"
        );
    }

    #[test]
    fn provider_selects_one_of_two_equal_ids() {
        let mut store = store_with_ids(&[(Provider::Pi, "run"), (Provider::Codex, "run")]);
        assert!(show(&mut store, "run", None, false).is_err());
        let text = show(&mut store, "run", Some(Provider::Codex), false).unwrap();
        assert!(text.starts_with("provider    codex\n"), "{text}");
    }

    #[test]
    fn long_output_is_shortened_only_in_the_timeline() {
        let output = "x".repeat(SHORT_LENGTH + 7);
        let mut store = TestStore::new();
        store.add(
            Provider::Claude,
            Session {
                events: vec![
                    Event {
                        line_no: 1,
                        role: Some("user".into()),
                        text: Some("Run it\u{1b}[31m".into()),
                        timestamp: Some("2026-01-01T00:00:00Z".into()),
                        ..Event::default()
                    },
                    Event {
                        line_no: 1,
                        block_no: 1,
                        kind: Kind::ToolCall,
                        text: Some("{}".into()),
                        tool_call_id: Some("c".into()),
                        tool_name: Some("Bash".into()),
                        ..Event::default()
                    },
                    Event {
                        line_no: 1,
                        block_no: 2,
                        kind: Kind::ToolResult,
                        text: Some(output.clone()),
                        tool_call_id: Some("c".into()),
                        is_error: Some(true),
                        ..Event::default()
                    },
                    Event {
                        line_no: 1,
                        block_no: 3,
                        role: Some("assistant".into()),
                        usage_json: Some("{}".into()),
                        ..Event::default()
                    },
                ],
                ..session("a", "2026-01-01")
            },
        );
        let text = show(&mut store, "a", None, false).unwrap();
        let timeline = text.split_once("\n\n").unwrap().1;
        assert_eq!(
            timeline,
            format!(
                "[2026-01-01T00:00:00Z] user\nRun it[31m\n\n[-] call Bash\n{{}}\n\n\
                 [-] result (error)\n{}\n... 7 more characters\n",
                "x".repeat(SHORT_LENGTH)
            )
        );

        let json: Value =
            serde_json::from_str(&show(&mut store, "a", None, true).unwrap()).unwrap();
        assert_eq!(json["session"]["external_id"], "a");
        assert_eq!(json["events"][2]["text"], output);
    }

    struct ClosedPipe;

    impl Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn closed_pipe_is_recognized_in_both_formats() {
        let mut store = store_with_ids(&[(Provider::Pi, "a")]);
        for as_json in [false, true] {
            let error = run(&mut store, "a", None, as_json, &mut ClosedPipe).unwrap_err();
            assert!(crate::is_closed_pipe(&*error), "json: {as_json}");
        }
    }
}
