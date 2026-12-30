pub const NAME: &str = env!("CARGO_PKG_NAME");

/// Used both by the `version` command and by the `--version` flag, so the two never disagree.
pub const VERSION_WITH_COMMIT_HASH: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("GIT_COMMIT_HASH"),
    ")"
);

pub fn version_info(name: &str, version_with_commit_hash: &str) -> String {
    format!("{name} {version_with_commit_hash}")
}

pub fn current() -> String {
    version_info(NAME, VERSION_WITH_COMMIT_HASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_reported_in_parentheses_after_the_version() {
        assert_eq!(
            version_info(
                "ai-session-persister",
                "0.1.0 (abade04e18c423daad72db8f3d1de1233574d736)"
            ),
            "ai-session-persister 0.1.0 (abade04e18c423daad72db8f3d1de1233574d736)"
        );
    }

    #[test]
    fn a_build_without_git_reports_unknown() {
        assert_eq!(
            version_info("ai-session-persister", "0.1.0 (unknown)"),
            "ai-session-persister 0.1.0 (unknown)"
        );
    }
}
