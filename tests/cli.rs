mod common;

use common::App;

#[test]
fn argument_errors_exit_with_1() {
    let app = App::new();
    for args in [
        &[][..],
        &["hook"],
        &["hook", "--provider", "cursor"],
        &["unknown"],
        &["version", "extra"],
    ] {
        let output = app.run(args);
        assert_eq!(output.code, 1, "{args:?}");
        assert_eq!(output.stdout, "", "{args:?}");
        assert_ne!(output.stderr, "", "{args:?}");
    }
}

#[test]
fn help_and_version_exit_with_0() {
    let app = App::new();
    for args in [&["--help"][..], &["--version"], &["archive", "--help"]] {
        let output = app.run(args);
        assert_eq!(output.code, 0, "{args:?}");
        assert_ne!(output.stdout, "", "{args:?}");
    }
}

#[test]
fn version_command_shows_the_version_and_the_full_commit_hash() {
    let output = App::new().run(&["version"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let prefix = format!("ai-session-persister {} (", env!("CARGO_PKG_VERSION"));
    let hash = output
        .stdout
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(")\n"))
        .unwrap_or_else(|| panic!("unexpected version output: {}", output.stdout));
    assert!(
        hash == "unknown" || (hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit())),
        "neither a commit hash nor the documented fallback: {hash}"
    );
}

#[test]
fn version_flag_matches_the_version_command() {
    let app = App::new();
    let expected = app.run(&["version"]).stdout;
    for flag in ["--version", "-V"] {
        let output = app.run(&[flag]);
        assert_eq!(output.code, 0, "{flag}: {}", output.stderr);
        assert_eq!(output.stdout, expected, "{flag}");
    }
}

#[test]
fn help_mentions_the_version_command() {
    let help = App::new().run(&["--help"]).stdout;
    assert!(
        help.lines()
            .any(|line| line.trim_start().starts_with("version ")),
        "{help}"
    );
}

#[test]
fn config_current_prints_the_default_and_creates_no_files() {
    let app = App::new();
    let output = app.run(&["config", "current"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert!(output.stdout.starts_with("db = "), "{}", output.stdout);
    assert!(
        output.stdout.contains("sessions.sqlite3"),
        "{}",
        output.stdout
    );
    assert_eq!(std::fs::read_dir(app.dir.path()).unwrap().count(), 0);
}

#[test]
fn config_location_prints_the_path_and_creates_no_files() {
    let app = App::new();
    let output = app.run(&["config", "location"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    let expected = app.path(".ai-session-persister").join("config.toml");
    assert_eq!(output.stdout, format!("{}\n", expected.display()));
    assert_eq!(std::fs::read_dir(app.dir.path()).unwrap().count(), 0);
}

#[test]
fn config_file_at_the_printed_location_is_used() {
    let app = App::new();
    let location = app.run(&["config", "location"]).stdout;
    let location = std::path::Path::new(location.trim_end());
    std::fs::create_dir(location.parent().unwrap()).unwrap();
    let db = app.path("from-config.sqlite3");
    std::fs::write(location, format!("db = '{}'", db.display())).unwrap();
    let output = app.run(&["config", "current"]);
    assert!(
        output.stdout.contains("from-config.sqlite3"),
        "{}",
        output.stdout
    );
}

#[test]
fn config_location_works_with_a_malformed_config_file() {
    let app = App::new();
    let expected = app.run(&["config", "location"]).stdout;
    std::fs::create_dir(app.path(".ai-session-persister")).unwrap();
    std::fs::write(app.path(".ai-session-persister/config.toml"), "db =").unwrap();
    let output = app.run(&["config", "location"]);
    assert_eq!(output.code, 0, "{}", output.stderr);
    assert_eq!(output.stdout, expected);
}

#[test]
fn malformed_config_file_is_reported() {
    let app = App::new();
    std::fs::create_dir(app.path(".ai-session-persister")).unwrap();
    std::fs::write(app.path(".ai-session-persister/config.toml"), "db =").unwrap();
    let output = app.run(&["session", "list"]);
    assert_eq!(output.code, 1);
    assert!(output.stderr.contains("config.toml"), "{}", output.stderr);
}
