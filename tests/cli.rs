use std::process::Command;

#[test]
fn runs() {
    let status = Command::new(env!("CARGO_BIN_EXE_ai-session-persister"))
        .status()
        .unwrap();
    assert!(status.success());
}
