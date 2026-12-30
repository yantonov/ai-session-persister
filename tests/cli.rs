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
fn unfinished_commands_say_so() {
    let output = App::new().run(&["archive", "delete", "--older-than", "1y"]);
    assert_eq!(output.code, 1);
    assert_eq!(output.stderr, "error: not implemented\n");
}

#[test]
fn malformed_config_file_is_reported() {
    let app = App::new();
    std::fs::create_dir(app.path(".ai-session-persister")).unwrap();
    std::fs::write(app.path(".ai-session-persister/config.toml"), "db =").unwrap();
    let output = app.run(&["list"]);
    assert_eq!(output.code, 1);
    assert!(output.stderr.contains("config.toml"), "{}", output.stderr);
}
