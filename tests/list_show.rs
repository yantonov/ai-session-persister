mod common;

use common::{App, fixture};

#[test]
fn list_of_an_empty_database() {
    let output = App::new().run(&["list"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.stdout.lines().count(), 1);
}

#[test]
fn list_shows_an_ingested_session_without_its_content() {
    let app = App::new();
    let transcript = fixture("claude/session.jsonl");
    app.run(&[
        "ingest",
        "--provider",
        "claude",
        transcript.to_str().unwrap(),
    ]);
    let output = app.run(&["list", "--provider", "claude", "--limit", "5"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert!(output.stdout.contains("claude-1"), "{}", output.stdout);
    assert!(output.stdout.contains("Fix the build"));
    assert!(!output.stdout.contains("Why does the build fail?"));
    assert!(app.path(".ai-session-persister/sessions.sqlite3").exists());
}
