mod claude;
mod codex;
mod pi;

use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use crate::Result;
use crate::cli::Provider;

const TITLE_LENGTH: usize = 80;

/// One transcript in the shape of the database schema.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Session {
    pub external_id: String,
    pub cwd: Option<String>,
    pub parent_external_id: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub started_at: Option<String>,
    pub updated_at: Option<String>,
    /// Every complete transcript line, unmodified. Line numbers start at 1.
    pub records: Vec<String>,
    pub events: Vec<Event>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Event {
    pub line_no: usize,
    pub block_no: usize,
    pub kind: Kind,
    pub timestamp: Option<String>,
    pub role: Option<String>,
    pub text: Option<String>,
    pub model: Option<String>,
    pub usage_json: Option<String>,
    pub native_id: Option<String>,
    pub native_parent_id: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: Option<bool>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Message,
    ToolCall,
    ToolResult,
    Checkpoint,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::ToolCall => "tool_call",
            Kind::ToolResult => "tool_result",
            Kind::Checkpoint => "checkpoint",
        }
    }
}

pub fn read(
    provider: Provider,
    transcript: &Path,
    connection: &Connection,
    home: &Path,
) -> Result<Session> {
    let content = std::fs::read(transcript)?;
    match provider {
        Provider::Claude => claude::parse(&content),
        Provider::Codex => {
            let index = std::fs::read_to_string(home.join(".codex/session_index.jsonl")).ok();
            codex::parse(&content, index.as_deref())
        }
        Provider::Pi => pi::parse(&content, connection),
    }
}

/// Without a newline, only a complete JSON object is safe to capture mid-write.
fn complete_lines(transcript: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(transcript);
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let last = transcript.rsplit(|&byte| byte == b'\n').next().unwrap();
    if last.is_empty() || !matches!(serde_json::from_slice(last), Ok(Value::Object(_))) {
        lines.pop();
    }
    lines
}

fn string(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

/// Message content is either a string or a list of typed blocks.
fn text_of(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    let texts: Vec<&str> = content
        .as_array()?
        .iter()
        .filter(|block| {
            matches!(
                block["type"].as_str(),
                Some("text" | "input_text" | "output_text")
            )
        })
        .filter_map(|block| block["text"].as_str())
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// Files and tool references have no text. Without a placeholder, a prompt would be missing from
/// the events and a tool call would look unfinished.
fn text_with_placeholders(content: &Value) -> Option<String> {
    let Some(blocks) = content.as_array() else {
        return text_of(content);
    };
    let texts: Vec<String> = blocks
        .iter()
        .filter_map(|block| {
            let (kind, detail) = match block["type"].as_str()? {
                "text" | "input_text" | "output_text" => return string(block, "text"),
                "image" | "input_image" => ("image", media_type(block)),
                "document" => ("document", media_type(block)),
                "tool_reference" => ("tool_reference", block["tool_name"].as_str()),
                _ => return None,
            };
            Some(format!("[{kind}: {}]", detail.unwrap_or("unknown")))
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

fn media_type(block: &Value) -> Option<&str> {
    let in_data_url = || {
        let (media_type, _) = block["image_url"]
            .as_str()?
            .strip_prefix("data:")?
            .split_once(';')?;
        Some(media_type)
    };
    block["source"]["media_type"]
        .as_str()
        .or_else(|| block["mimeType"].as_str())
        .or_else(in_data_url)
}

/// Tool arguments: some harnesses store them as a string, others as an object.
fn json_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

fn title_from(message: &str) -> Option<String> {
    let line = message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    Some(line.chars().take(TITLE_LENGTH).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn final_line_without_a_newline_must_be_a_complete_json_object() {
        assert_eq!(complete_lines(br#"{"id":1}"#), [r#"{"id":1}"#]);
        assert_eq!(complete_lines(b"{}\n {\"id\":2} "), ["{}", " {\"id\":2} "]);
        assert_eq!(complete_lines(b"{}\n{\"id\":"), ["{}"]);
        assert_eq!(complete_lines(b"{}\n[]"), ["{}"]);
        assert_eq!(complete_lines(b"{}\n{\"id\":\"\xff\"}"), ["{}"]);
    }

    #[test]
    fn terminated_lines_are_kept_verbatim() {
        assert_eq!(complete_lines(b"one\ntwo\nthr"), ["one", "two"]);
        assert_eq!(complete_lines(b"one\n\ntwo\n"), ["one", "", "two"]);
        assert!(complete_lines(b"").is_empty());
    }

    #[test]
    fn text_of_strings_and_blocks() {
        assert_eq!(text_of(&json!("plain")).as_deref(), Some("plain"));
        let blocks = json!([{"type": "text", "text": "a"}, {"type": "image"},
                            {"type": "output_text", "text": "b"}]);
        assert_eq!(text_of(&blocks).as_deref(), Some("a\nb"));
        assert_eq!(text_of(&json!([{"type": "image"}])), None);
        assert_eq!(text_of(&Value::Null), None);
    }

    #[test]
    fn title_is_the_first_line_cut_by_characters() {
        assert_eq!(title_from("\n  First \nsecond").as_deref(), Some("First"));
        let long = "é".repeat(100);
        assert_eq!(title_from(&long).unwrap(), "é".repeat(80));
        assert_eq!(title_from(" \n"), None);
    }
}
