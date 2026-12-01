//! `cc-switch-cli --ssh [user@]host …` (MO-07): run the command on another
//! machine through the user's own `ssh`, as `cc-switch-cli --json …`, and
//! render the JSON here. No new network listener: authentication, host
//! keys and jump hosts are whatever the user's ssh config says.
//!
//! * Mutations are confirmed locally, then sent with `--yes`.
//! * The remote error keeps its exit code and `AppError` code (the remote
//!   CLI prints `{"error": {code, message, exit}}` with `--json`).
//! * `ssh` itself failing (exit 255: unreachable host, auth) maps to
//!   exit code 3, like `--remote` when the app is not running.
//! * `CC_SWITCH_SSH` overrides the ssh program (tests use a fake one).

use std::io::Write;
use std::process::Stdio;

use serde_json::Value;

use super::{exit, format, print_error, CliError, Command, Options};

/// Options that only make sense on this side.
const LOCAL_FLAGS: &[&str] = &["--json", "-q", "--quiet", "-y", "--yes"];
const LOCAL_VALUE_FLAGS: &[&str] = &["--ssh", "--ssh-cli"];

/// Quote one word for the remote POSIX shell.
pub(super) fn shell_quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:@,+%".contains(c))
    {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// The arguments for the remote CLI: the user's, without local-only
/// options, plus `--json` (and `--yes` for a confirmed mutation).
pub(super) fn remote_args(args: &[String], mutation: bool) -> Vec<String> {
    let mut out = vec!["--json".to_string()];
    if mutation {
        out.push("--yes".into());
    }
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--" {
            out.push(arg.clone());
            out.extend(it.by_ref().cloned());
            break;
        }
        if LOCAL_FLAGS.contains(&arg.as_str()) {
            continue;
        }
        if LOCAL_VALUE_FLAGS.contains(&arg.as_str()) {
            it.next();
            continue;
        }
        if LOCAL_VALUE_FLAGS
            .iter()
            .any(|f| arg.starts_with(&format!("{f}=")))
        {
            continue;
        }
        out.push(arg.clone());
    }
    out
}

fn supported(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::Status
            | Command::List { .. }
            | Command::Switch { .. }
            | Command::ProfileList
            | Command::ProfileActivate { .. }
            | Command::ProxyStatus
            | Command::UsageToday { .. }
    )
}

/// The remote CLI's JSON error, if its stderr holds one.
fn remote_error(stderr: &str) -> Option<(CliError, Option<i32>)> {
    stderr.lines().rev().find_map(|line| {
        let v: Value = serde_json::from_str(line.trim()).ok()?;
        let e = v.get("error")?;
        Some((
            CliError {
                code: e.get("code").and_then(Value::as_str).map(String::from),
                message: e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            },
            e.get("exit").and_then(Value::as_i64).map(|c| c as i32),
        ))
    })
}

pub(super) fn execute(
    host: &str,
    cmd: &Command,
    opts: &Options,
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let fail = |err: &mut dyn Write, msg: String, code: i32| {
        print_error(err, opts, &CliError::from(msg), code);
        code
    };
    if host.trim().is_empty() || host.starts_with('-') {
        return fail(err, format!("invalid --ssh host: {host}"), exit::USAGE);
    }
    if !supported(cmd) {
        return fail(
            err,
            "this command cannot run over --ssh (status, list, switch, profile, proxy status, usage)"
                .into(),
            exit::USAGE,
        );
    }
    if cmd.is_mutation() && !opts.yes && !super::confirm(cmd, opts, err) {
        return exit::USAGE;
    }
    let cli = opts.ssh_cli.as_deref().unwrap_or(super::BIN);
    let remote_command = std::iter::once(cli.to_string())
        .chain(remote_args(args, cmd.is_mutation()))
        .map(|w| shell_quote(&w))
        .collect::<Vec<_>>()
        .join(" ");
    let ssh = std::env::var("CC_SWITCH_SSH").unwrap_or_else(|_| "ssh".into());
    let output = std::process::Command::new(&ssh)
        .arg("-T")
        .arg("--")
        .arg(host)
        .arg(&remote_command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let output = match output {
        Ok(o) => o,
        Err(e) => return fail(err, format!("cannot run {ssh}: {e}"), exit::UNREACHABLE),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let status = output.status.code().unwrap_or(exit::FAILED);
    if !output.status.success() {
        if let Some((e, code)) = remote_error(&stderr) {
            let code = code.unwrap_or(status);
            print_error(err, opts, &e, code);
            return code;
        }
        let detail = stderr.trim();
        return match status {
            255 => fail(
                err,
                format!("ssh to {host} failed: {detail}"),
                exit::UNREACHABLE,
            ),
            127 => fail(
                err,
                format!("{cli} was not found on {host} (use --ssh-cli PATH): {detail}"),
                exit::FAILED,
            ),
            code => fail(err, format!("remote command failed: {detail}"), code),
        };
    }
    let value: Value = match serde_json::from_str(stdout.trim()) {
        Ok(v) => v,
        Err(e) => {
            return fail(
                err,
                format!("unexpected output from {cli} on {host}: {e}"),
                exit::FAILED,
            )
        }
    };
    if opts.json {
        let _ = writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else if !opts.quiet {
        let app_running = value
            .get("running")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let _ = write!(out, "{}", format::human(cmd, &value, app_running));
    }
    exit::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn quoting_is_shell_safe() {
        assert_eq!(shell_quote("list"), "list");
        assert_eq!(shell_quote("My Provider"), "'My Provider'");
        assert_eq!(shell_quote("it's; rm -rf /"), r"'it'\''s; rm -rf /'");
        assert_eq!(shell_quote("$(id)"), "'$(id)'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn local_options_are_not_forwarded() {
        let args = s(&[
            "--ssh",
            "dev@box",
            "-q",
            "--json",
            "--ssh-cli=/opt/cc",
            "--scope",
            "codex",
            "switch",
            "claude",
            "Beta",
        ]);
        assert_eq!(
            remote_args(&args, true),
            s(&["--json", "--yes", "--scope", "codex", "switch", "claude", "Beta"])
        );
    }

    #[test]
    fn remote_json_errors_are_parsed() {
        let (e, code) = remote_error(
            "warning\n{\"error\":{\"code\":\"INVALID_INPUT\",\"message\":\"no claude provider named 'x'\",\"exit\":1}}\n",
        )
        .unwrap();
        assert_eq!(e.code.as_deref(), Some("INVALID_INPUT"));
        assert_eq!(code, Some(1));
        assert!(remote_error("error: plain").is_none());
    }
}
