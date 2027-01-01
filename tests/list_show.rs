mod common;

use common::{App, fixture};

fn app_with_empty_database() -> App {
    let app = App::new();
    std::fs::create_dir(app.path("empty")).unwrap();
    let output = app.run(&["ingest", "--provider", "claude", "empty"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    app
}

#[test]
fn missing_database_is_reported_and_not_created() {
    let app = App::new();
    for command in [
        &["session", "list"][..],
        &["session", "show", "--session-id", "a"],
        &["stats", "sessions"],
        &["stats", "db"],
        &[
            "archive",
            "export",
            "--older-than",
            "1y",
            "--output",
            "o.db",
        ],
        &["archive", "delete", "--older-than", "1y"],
    ] {
        let output = app.run(command);
        assert_eq!(output.code, 1, "{command:?}");
        assert!(output.stderr.contains("no such database"), "{command:?}");

        let output = app.run(&[&["--db", "typo/x.db"], command].concat());
        assert_eq!(output.code, 1, "{command:?}");
        assert_eq!(output.stdout, "", "{command:?}");
        assert_eq!(
            output.stderr, "error: typo/x.db: no such database; hook and ingest create it\n",
            "{command:?}"
        );
    }
    assert_eq!(std::fs::read_dir(app.dir.path()).unwrap().count(), 0);
}

#[test]
fn database_of_another_program_is_reported_and_unchanged() {
    let transcript = fixture("claude/session.jsonl");
    let transcript = transcript.to_str().unwrap();
    let payload = serde_json::json!({"transcript_path": transcript}).to_string();
    for (version, id) in [(0, 0), (1, 0), (1, 123)] {
        let app = App::new();
        let path = app.path("other.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "CREATE TABLE sessions(x); CREATE TABLE records(x); CREATE TABLE events(x);
                 PRAGMA user_version = {version}; PRAGMA application_id = {id}"
            ))
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        for command in [
            &["session", "list"][..],
            &["ingest", "--provider", "claude", transcript],
            &["hook", "--provider", "claude"],
        ] {
            let output = app.run_with_stdin(&[&["--db", "other.db"], command].concat(), &payload);
            assert_eq!(output.code, 1, "{version} {command:?}");
            assert_eq!(output.stdout, "", "{version} {command:?}");
            assert_eq!(
                output.stderr, "error: other.db: not a session database\n",
                "{version} {command:?}"
            );
            assert!(
                std::fs::read(&path).unwrap() == before,
                "{version} {command:?}"
            );
        }
    }
}

#[test]
fn list_of_an_empty_database() {
    let output = app_with_empty_database().run(&["session", "list"]);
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
    let output = app.run(&["session", "list", "--provider", "claude", "--limit", "5"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert!(output.stdout.contains("claude-1"), "{}", output.stdout);
    assert!(output.stdout.contains("Fix the build"));
    assert!(!output.stdout.contains("Why does the build fail?"));
    assert!(app.path(".ai-session-persister/sessions.sqlite3").exists());
}

#[test]
fn show_prints_the_timeline() {
    let app = App::new();
    let transcript = fixture("claude/session.jsonl");
    app.run(&[
        "ingest",
        "--provider",
        "claude",
        transcript.to_str().unwrap(),
    ]);
    let output = app.run(&["session", "show", "--session-id", "claude"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert!(output.stdout.contains("] call Bash\n{\"command\":\"make\""));
    assert!(
        output
            .stdout
            .contains("] result (error)\nmake: *** no rule\n")
    );
}

#[test]
fn show_of_an_unknown_id_exits_with_1() {
    let output = app_with_empty_database().run(&["session", "show", "--session-id", "nope"]);
    assert_eq!(output.code, 1);
    assert_eq!(output.stderr, "error: no session matches nope\n");
}
