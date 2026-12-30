mod common;

use common::{App, fixture};

fn app_with_session() -> App {
    let app = App::new();
    let transcript = fixture("claude/session.jsonl");
    // The fixture is from 1 January 2026, and tests may run in the same year.
    let text = std::fs::read_to_string(transcript).unwrap();
    std::fs::write(
        app.path("a.jsonl"),
        text.replace("2026-01-01T", "2020-01-01T"),
    )
    .unwrap();
    let output = app.run(&["ingest", "--provider", "claude", "a.jsonl"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    app
}

#[test]
fn other_commands_can_read_an_export() {
    let app = app_with_session();
    let output = app.run(&[
        "archive",
        "export",
        "--older-than",
        "1y",
        "--output",
        "old.db",
    ]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let list = app.run(&["--db", "old.db", "session", "list"]);
    assert!(list.stdout.contains("claude-1"), "{}", list.stdout);
    let show = app.run(&[
        "--db",
        "old.db",
        "session",
        "show",
        "--session-id",
        "claude-1",
        "--json",
    ]);
    let original = app.run(&["session", "show", "--session-id", "claude-1", "--json"]);
    assert_eq!(show.stdout, original.stdout);
}

#[test]
fn delete_from_a_script_is_refused() {
    let app = app_with_session();
    let output = app.run_with_stdin(&["archive", "delete", "--older-than", "1y"], "yes\n");
    assert_eq!(output.code, 1);
    assert!(output.stderr.contains("terminal"), "{}", output.stderr);
    assert!(app.run(&["session", "list"]).stdout.contains("claude-1"));
}
