mod common;

use common::{App, fixture};

fn rows(app: &App) -> Vec<String> {
    let database = rusqlite::Connection::open(app.path("test.db")).unwrap();
    let mut statement = database
        .prepare(
            "SELECT concat_ws('|', s.id, s.provider, s.external_id, s.source_path, r.line_no, r.raw,
                              e.block_no, e.kind, e.text)
             FROM sessions s JOIN records r ON r.session_id = s.id
             LEFT JOIN events e ON e.session_id = s.id AND e.line_no = r.line_no
             ORDER BY s.id, r.line_no, e.block_no",
        )
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn ingesting_twice_leaves_identical_rows() {
    let app = App::new();
    let transcript = fixture("claude/session.jsonl");
    let args = [
        "--db",
        "test.db",
        "ingest",
        "--provider",
        "claude",
        transcript.to_str().unwrap(),
    ];
    let output = app.run(&args);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.stdout, "stored 1 transcripts\n");
    let first = rows(&app);
    assert_eq!(first.len(), 6);
    assert_eq!(app.run(&args).code, 0);
    assert_eq!(rows(&app), first);
}

#[test]
fn older_backup_with_different_line_endings_preserves_the_full_transcript() {
    let header = r#"{"type":"session","id":"a"}"#;
    for (original, backup) in [("\n", "\r\n"), ("\r\n", "\n")] {
        let app = App::new();
        let path = app.path("session.jsonl");
        let args = [
            "--db",
            "test.db",
            "ingest",
            "--provider",
            "pi",
            "session.jsonl",
        ];
        std::fs::write(&path, format!("{header}{original}{{}}{original}")).unwrap();
        assert_eq!(app.run(&args).code, 0);
        let full = rows(&app);
        assert_eq!(full.len(), 2);

        std::fs::write(&path, format!("{header}{backup}")).unwrap();
        assert_eq!(app.run(&args).code, 0);
        assert_eq!(rows(&app), full);
    }
}

#[test]
fn a_failing_file_does_not_stop_the_others() {
    let app = App::new();
    std::fs::create_dir(app.path("in")).unwrap();
    std::fs::write(app.path("in/a-broken.jsonl"), "{}\n").unwrap();
    std::fs::copy(fixture("claude/session.jsonl"), app.path("in/b.jsonl")).unwrap();
    let output = app.run(&[
        "--db",
        "test.db",
        "ingest",
        "--provider",
        "claude",
        "in",
        "missing.jsonl",
    ]);
    assert_eq!(output.code, 1);
    assert_eq!(output.stdout, "stored 1 transcripts\n");
    assert!(
        output.stderr.contains("a-broken.jsonl"),
        "{}",
        output.stderr
    );
    assert!(output.stderr.contains("missing.jsonl"), "{}", output.stderr);
    assert_eq!(rows(&app).len(), 6);
}

#[test]
fn transcript_of_another_provider_is_an_error_that_names_the_argument() {
    let app = App::new();
    for (provider, other) in [("claude", "pi"), ("codex", "claude"), ("pi", "codex")] {
        let transcript = fixture(&format!("{other}/session.jsonl"));
        let output = app.run(&[
            "ingest",
            "--provider",
            provider,
            transcript.to_str().unwrap(),
        ]);
        assert_eq!(output.code, 1, "{provider}");
        let lines: Vec<&str> = output.stderr.lines().collect();
        assert_eq!(lines.len(), 2, "{}", output.stderr);
        assert!(lines[0].starts_with("error: "), "{}", output.stderr);
        assert!(lines[0].ends_with("check --provider"), "{}", output.stderr);
        assert_eq!(lines[1], "error: failed to store 1 transcripts");
    }
}

#[test]
fn codex_transcript_is_ingested() {
    let app = App::new();
    let transcript = fixture("codex/session.jsonl");
    let output = app.run(&[
        "ingest",
        "--provider",
        "codex",
        transcript.to_str().unwrap(),
    ]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let output = app.run(&["session", "show", "--session-id", "codex-1"]);
    assert!(
        output.stdout.contains("call apply_patch"),
        "{}",
        output.stdout
    );
}

#[test]
fn pi_transcript_is_ingested() {
    let app = App::new();
    let transcript = fixture("pi/session.jsonl");
    let output = app.run(&["ingest", "--provider", "pi", transcript.to_str().unwrap()]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let output = app.run(&["session", "show", "--session-id", "pi-1"]);
    assert!(output.stdout.contains("a.txt"), "{}", output.stdout);
}

#[test]
fn codex_title_comes_from_the_index_in_the_home_directory() {
    let app = App::new();
    std::fs::create_dir(app.path(".codex")).unwrap();
    std::fs::write(
        app.path(".codex/session_index.jsonl"),
        "{\"id\":\"codex-1\",\"thread_name\":\"Named thread\"}\n",
    )
    .unwrap();
    let transcript = fixture("codex/session.jsonl");
    app.run(&[
        "ingest",
        "--provider",
        "codex",
        transcript.to_str().unwrap(),
    ]);
    let output = app.run(&["session", "list"]);
    assert!(output.stdout.contains("Named thread"), "{}", output.stdout);
}
