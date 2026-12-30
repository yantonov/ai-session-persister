use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::Result;
use crate::cli::Provider;

const BINARY: &str = "ai-session-persister";
const PI_EXTENSION: &str = include_str!("pi_extension.ts");

/// `database` is the value of `--db`. Without it, the hook finds the database by itself.
pub fn run(provider: Provider, database: Option<&Path>, out: &mut dyn Write) -> Result<()> {
    let database = database.map(absolute).transpose()?;
    let text = match provider {
        Provider::Claude => claude(database.as_deref())?,
        Provider::Codex => codex(database.as_deref())?,
        Provider::Pi => pi(database.as_deref())?,
    };
    Ok(writeln!(
        out,
        "{text}\n\n{BINARY} must be on the PATH of the harness. If it is not, write its absolute \
         path instead."
    )?)
}

/// Forward slashes also work on Windows, and shells do not treat them as escapes.
fn absolute(database: &Path) -> Result<String> {
    let path = std::path::absolute(database)?.display().to_string();
    Ok(if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path
    })
}

fn arguments(provider: Provider, database: Option<&str>) -> Vec<String> {
    let mut arguments: Vec<&str> = Vec::new();
    if let Some(database) = database {
        arguments.extend(["--db", database]);
    }
    arguments.extend(["hook", "--provider", provider.name()]);
    arguments.into_iter().map(str::to_owned).collect()
}

fn claude(database: Option<&str>) -> Result<String> {
    let hooks = hooks(&["Stop", "SubagentStop", "SessionEnd"], |_| {
        json!({
            "type": "command",
            "command": BINARY,
            "args": arguments(Provider::Claude, database),
            "timeout": 30,
        })
    });
    Ok(format!(
        "Merge into ~/.claude/settings.json. Append to existing hook lists, do not replace them.\
         \n\n{}",
        serde_json::to_string_pretty(&hooks)?
    ))
}

fn codex(database: Option<&str>) -> Result<String> {
    let mut command = vec![BINARY.to_owned()];
    for argument in arguments(Provider::Codex, database) {
        command.push(quoted(&argument)?);
    }
    let hooks = hooks(&["Stop", "SubagentStop", "SessionEnd"], |event| {
        // Codex allows at most 3 seconds at the end of a session.
        let timeout = if event == "SessionEnd" { 3 } else { 30 };
        json!({"type": "command", "command": command.join(" "), "timeout": timeout})
    });
    Ok(format!(
        "Merge into ~/.codex/hooks.json. Append to existing hook lists, do not replace them.\n\
         Then run /hooks in Codex and trust the new hooks; they do not run before that.\n\n{}",
        serde_json::to_string_pretty(&hooks)?
    ))
}

fn pi(database: Option<&str>) -> Result<String> {
    let arguments = serde_json::to_string(&arguments(Provider::Pi, database))?;
    Ok(format!(
        "Save as ~/.pi/agent/extensions/{BINARY}.ts, then run /reload in Pi. It is a separate \
         file,\nso existing extensions stay as they are.\n\n{}",
        PI_EXTENSION
            .replace("\r\n", "\n")
            .replace("\"ARGUMENTS\"", &arguments)
            .trim_end()
    ))
}

fn hooks(events: &[&str], handler: impl Fn(&str) -> Value) -> Value {
    let events: Map<String, Value> = events
        .iter()
        .map(|event| (event.to_string(), json!([{"hooks": [handler(event)]}])))
        .collect();
    json!({ "hooks": events })
}

/// Codex runs the command in a shell. Which one is not known, so characters that shells treat
/// differently inside double quotes are refused.
fn quoted(argument: &str) -> Result<String> {
    if argument.contains(['"', '$', '`', '\\', '%', '!']) {
        return Err(format!("cannot be quoted safely for a shell: {argument}").into());
    }
    Ok(if argument.contains(|char: char| !is_plain(char)) {
        format!("\"{argument}\"")
    } else {
        argument.to_owned()
    })
}

fn is_plain(char: char) -> bool {
    char.is_ascii_alphanumeric() || "-_./:".contains(char)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATABASE: &str = "/my data/s.sqlite3";

    fn output(provider: Provider, database: Option<&str>) -> String {
        let mut out = Vec::new();
        run(provider, database.map(Path::new), &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    fn handlers(output: &str) -> Vec<(String, Value)> {
        let json = &output[output.find('{').unwrap()..=output.rfind('}').unwrap()];
        let value: Value = serde_json::from_str(json).unwrap();
        value["hooks"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(event, groups)| (event.clone(), groups[0]["hooks"][0].clone()))
            .collect()
    }

    #[test]
    fn claude_uses_the_exec_form_for_all_events() {
        let output = output(Provider::Claude, None);
        assert!(output.contains("~/.claude/settings.json"));
        assert!(output.contains("Append"));
        let handler = json!({"type": "command", "command": "ai-session-persister",
            "args": ["hook", "--provider", "claude"], "timeout": 30});
        assert_eq!(
            handlers(&output),
            [
                ("Stop".to_owned(), handler.clone()),
                ("SubagentStop".to_owned(), handler.clone()),
                ("SessionEnd".to_owned(), handler),
            ]
        );
    }

    #[test]
    fn codex_has_a_short_timeout_at_the_end() {
        let output = output(Provider::Codex, None);
        assert!(output.contains("~/.codex/hooks.json"));
        assert!(output.contains("/hooks"));
        let handler = |timeout| {
            json!({"type": "command", "timeout": timeout,
                "command": "ai-session-persister hook --provider codex"})
        };
        assert_eq!(
            handlers(&output),
            [
                ("Stop".to_owned(), handler(30)),
                ("SubagentStop".to_owned(), handler(30)),
                ("SessionEnd".to_owned(), handler(3)),
            ]
        );
    }

    #[test]
    fn database_with_a_space_survives() {
        let expected = absolute(Path::new(DATABASE)).unwrap();
        let claude = &handlers(&output(Provider::Claude, Some(DATABASE)))[0].1;
        assert_eq!(
            claude["args"],
            json!(["--db", expected, "hook", "--provider", "claude"])
        );
        let codex = &handlers(&output(Provider::Codex, Some(DATABASE)))[0].1;
        assert_eq!(
            codex["command"],
            format!("ai-session-persister --db \"{expected}\" hook --provider codex")
        );
        assert!(output(Provider::Pi, Some(DATABASE)).contains(&format!("\"{expected}\"")));
    }

    #[test]
    fn unsafe_path_is_refused_for_a_shell() {
        assert!(quoted("/data/$(id)/db").is_err());
        assert_eq!(quoted("C:/data/db").unwrap(), "C:/data/db");
    }

    #[test]
    fn pi_extension_uses_the_documented_events() {
        let output = output(Provider::Pi, None);
        for part in [
            "~/.pi/agent/extensions/ai-session-persister.ts",
            "@earendil-works/pi-coding-agent",
            r#"pi.on("agent_settled""#,
            r#"pi.on("session_shutdown""#,
            r#"["hook","--provider","pi"]"#,
        ] {
            assert!(output.contains(part), "{part}");
        }
        assert!(!output.contains("ARGUMENTS"));
    }
}
