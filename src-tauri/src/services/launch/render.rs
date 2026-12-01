//! Render a [`LaunchPlan`] as terminal script lines (AG-03).
//!
//! macOS and Linux run a POSIX `sh` launcher script; Windows runs a batch
//! file. Environment variables are set only around the CLI call and unset
//! afterwards, so the interactive shell the terminal falls back to does not
//! keep the provider's key; temp files are removed after the CLI exits.

use std::path::Path;

use super::LaunchPlan;

/// Quote for POSIX `sh`: always single quotes.
pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// The CLI call (program + args), quoted for `sh`.
pub fn posix_command(plan: &LaunchPlan) -> String {
    std::iter::once(plan.program.as_str())
        .chain(plan.args.iter().map(String::as_str))
        .map(sh_quote)
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `export` lines before the call and `unset` lines after it.
pub fn posix_env(plan: &LaunchPlan) -> (String, String) {
    let vars: Vec<&(String, String)> = plan.env.iter().filter(|(k, _)| valid_env_name(k)).collect();
    let set = vars
        .iter()
        .map(|(k, v)| format!("export {k}={}\n", sh_quote(v)))
        .collect();
    let unset = if vars.is_empty() {
        String::new()
    } else {
        format!(
            "unset {}\n",
            vars.iter()
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    (set, unset)
}

/// `rm -rf` of the temp paths plus the launcher script itself (for `trap`).
pub fn posix_cleanup(plan: &LaunchPlan, script: &Path) -> String {
    let mut paths: Vec<String> = plan
        .temp_paths
        .iter()
        .map(|p| sh_quote(&p.display().to_string()))
        .collect();
    paths.push(sh_quote(&script.display().to_string()));
    format!("rm -rf {}", paths.join(" "))
}

/// Quote one argument for a `call` line in a batch file: `%` is doubled twice
/// (the batch parser and `call` each expand once), `"` becomes `\"`, and the
/// argument is wrapped in quotes when it has spaces or cmd metacharacters.
pub fn cmd_quote_arg(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.chars().any(|c| {
            matches!(
                c,
                ' ' | '\t'
                    | '"'
                    | '&'
                    | '|'
                    | '<'
                    | '>'
                    | '^'
                    | '('
                    | ')'
                    | '%'
                    | '!'
                    | ','
                    | ';'
                    | '='
            )
        });
    let escaped = value.replace('%', "%%%%").replace('"', "\\\"");
    if needs_quotes {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

/// Batch-file value inside `set "K=V"`: only `%` needs doubling.
pub fn cmd_env_value(value: &str) -> String {
    value.replace('%', "%%")
}

/// Batch lines (CRLF) that set the env, `call` the CLI, unset the env and
/// delete the temp paths.
pub fn windows_lines(plan: &LaunchPlan) -> String {
    let mut out = String::new();
    let vars: Vec<&(String, String)> = plan.env.iter().filter(|(k, _)| valid_env_name(k)).collect();
    for (k, v) in &vars {
        out.push_str(&format!("set \"{k}={}\"\r\n", cmd_env_value(v)));
    }
    let call = std::iter::once(plan.program.as_str())
        .chain(plan.args.iter().map(String::as_str))
        .map(cmd_quote_arg)
        .collect::<Vec<_>>()
        .join(" ");
    out.push_str(&format!("call {call}\r\n"));
    for (k, _) in &vars {
        out.push_str(&format!("set \"{k}=\"\r\n"));
    }
    for path in &plan.temp_paths {
        let p = cmd_env_value(&path.display().to_string());
        if is_dir_path(path) {
            out.push_str(&format!("rmdir /s /q \"{p}\" >nul 2>&1\r\n"));
        } else {
            out.push_str(&format!("del \"{p}\" >nul 2>&1\r\n"));
        }
    }
    out
}

fn is_dir_path(path: &Path) -> bool {
    path.is_dir()
        || path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("cc_switch_grok_"))
}

/// The POSIX launcher body (without the shebang and `trap`): exports, the
/// call through the user's shell (`shell_wrap` wraps a command string for
/// the user's interactive shell), unsets.
pub fn posix_lines(plan: &LaunchPlan, shell_wrap: impl Fn(&str) -> String) -> String {
    let (set, unset) = posix_env(plan);
    format!("{set}{}\n{unset}", shell_wrap(&posix_command(plan)))
}
