use std::io::Write;
use std::path::Path;

use serde_json::Value;

use super::store_transcript;
use crate::Result;
use crate::cli::Provider;
use crate::store::Store;

pub fn run(
    open: impl FnOnce() -> Result<Store>,
    provider: Provider,
    payload: &str,
    home: &Path,
    out: &mut dyn Write,
) -> Result<()> {
    let payload: Value =
        serde_json::from_str(payload).map_err(|error| format!("invalid hook payload: {error}"))?;
    if let Some(transcript) = transcript_path(&payload) {
        store_transcript(&mut open()?, provider, Path::new(transcript), home)?;
    }
    // Harnesses read the output as JSON; an empty object asks for nothing.
    Ok(writeln!(out, "{{}}")?)
}

/// For a subagent, `transcript_path` is the transcript of its parent.
fn transcript_path(payload: &Value) -> Option<&str> {
    let key = if payload["hook_event_name"] == "SubagentStop" {
        "agent_transcript_path"
    } else {
        "transcript_path"
    };
    payload[key].as_str()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transcript_of_the_session() {
        let payload = json!({"hook_event_name": "Stop", "transcript_path": "a.jsonl"});
        assert_eq!(transcript_path(&payload), Some("a.jsonl"));
        assert_eq!(
            transcript_path(&json!({"transcript_path": "a"})),
            Some("a"),
            "the Pi extension sends no event name"
        );
        assert_eq!(transcript_path(&json!({"transcript_path": null})), None);
        assert_eq!(transcript_path(&json!({})), None);
    }

    #[test]
    fn transcript_of_a_subagent_is_never_the_parent() {
        let payload = json!({"hook_event_name": "SubagentStop", "transcript_path": "parent",
                             "agent_transcript_path": "child"});
        assert_eq!(transcript_path(&payload), Some("child"));
        let payload = json!({"hook_event_name": "SubagentStop", "transcript_path": "parent",
                             "agent_transcript_path": null});
        assert_eq!(transcript_path(&payload), None);
    }
}
