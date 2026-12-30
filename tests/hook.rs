mod common;

use std::io::Write;

use common::{App, Output, fixture};

const HOOK: [&str; 5] = ["--db", "test.db", "hook", "--provider", "claude"];

fn payload(event: &str, transcript: &str, agent_transcript: Option<&str>) -> String {
    serde_json::json!({
        "session_id": "id-in-the-payload",
        "hook_event_name": event,
        "transcript_path": transcript,
        "agent_transcript_path": agent_transcript,
    })
    .to_string()
}

fn session_path() -> String {
    fixture("claude/session.jsonl").to_str().unwrap().to_owned()
}

fn assert_nothing_to_say(output: &Output) {
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.stdout, "{}\n");
}

fn query(app: &App, sql: &str) -> String {
    rusqlite::Connection::open(app.path("test.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const ALL_SESSIONS: &str = "SELECT group_concat(concat_ws(' ', external_id, parent_external_id,
        (SELECT COUNT(*) FROM records WHERE session_id = id)), ', ' ORDER BY external_id)
    FROM sessions";

#[test]
fn stores_the_session_under_the_id_in_the_transcript() {
    let app = App::new();
    let output = app.run_with_stdin(&HOOK, &payload("Stop", &session_path(), None));
    assert_nothing_to_say(&output);
    assert_eq!(query(&app, ALL_SESSIONS), "claude-1 6");
}

#[test]
fn missing_transcript_path_stores_nothing() {
    let app = App::new();
    for input in ["{}", r#"{"transcript_path": null}"#] {
        assert_nothing_to_say(&app.run_with_stdin(&HOOK, input));
    }
    assert!(!app.path("test.db").exists());
}

#[test]
fn subagent_is_stored_and_the_parent_is_unchanged() {
    let app = App::new();
    app.run_with_stdin(&HOOK, &payload("Stop", &session_path(), None));
    std::fs::write(
        app.path("agent.jsonl"),
        concat!(
            r#"{"type":"user","sessionId":"claude-1","agentId":"agent-1","#,
            r#""message":{"role":"user","content":"Search"}}"#,
            "\n"
        ),
    )
    .unwrap();
    let input = payload("SubagentStop", &session_path(), Some("agent.jsonl"));
    assert_nothing_to_say(&app.run_with_stdin(&HOOK, &input));
    assert_eq!(query(&app, ALL_SESSIONS), "agent-1 claude-1 1, claude-1 6");
}

#[test]
fn failures_exit_with_1_and_print_nothing_to_stdout() {
    let app = App::new();
    let missing_file = payload("Stop", "missing.jsonl", None);
    for (args, input) in [
        (&HOOK[..], "not json"),
        (&HOOK[..], ""),
        (&HOOK[..], "[]"),
        (&HOOK[..], r#"{"transcript_path": 5}"#),
        (&HOOK[..], missing_file.as_str()),
        (&["hook"][..], "{}"),
        (&["hook", "--provider", "claude", "--unknown"][..], "{}"),
    ] {
        let output = app.run_with_stdin(args, input);
        assert_eq!(output.code, 1, "{args:?} {input}");
        assert_eq!(output.stdout, "", "{args:?} {input}");
        assert_ne!(output.stderr, "", "{args:?} {input}");
    }
}

#[test]
fn unusable_payload_is_explained() {
    let app = App::new();
    for (input, reason) in [
        ("", "no hook payload on stdin"),
        ("[]", "invalid hook payload: expected a JSON object"),
        (
            r#"{"transcript_path": 5}"#,
            "invalid hook payload: transcript_path must be a string",
        ),
        (
            r#"{"hook_event_name": "SubagentStop", "agent_transcript_path": {}}"#,
            "invalid hook payload: agent_transcript_path must be a string",
        ),
    ] {
        let output = app.run_with_stdin(&HOOK, input);
        assert_eq!(output.code, 1, "{input}");
        assert_eq!(output.stderr, format!("error: {reason}\n"), "{input}");
    }
}

#[test]
fn parallel_hooks_on_a_new_database_leave_one_session() {
    let app = App::new();
    let input = payload("Stop", &session_path(), None);
    let mut children: Vec<_> = (0..16)
        .map(|_| app.command(&HOOK).spawn().unwrap())
        .collect();
    // All processes are waiting for input by now, so they start storing together.
    for child in &mut children {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
    }
    for child in children {
        let output = child.wait_with_output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
    }
    assert_eq!(query(&app, ALL_SESSIONS), "claude-1 6");
    assert_eq!(
        query(&app, "SELECT CAST(COUNT(*) AS TEXT) FROM events"),
        "5"
    );
}

#[test]
fn hook_config_creates_no_files() {
    let app = App::new();
    for provider in ["claude", "codex", "pi"] {
        let output = app.run(&["config", "hook", "--provider", provider]);
        assert_eq!(output.code, 0, "{}", output.stderr);
        assert!(!output.stdout.contains("--db"), "{}", output.stdout);
    }
    assert_eq!(std::fs::read_dir(app.dir.path()).unwrap().count(), 0);
}
