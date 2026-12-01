//! `cc-switch-cli run` (AG-02): start a CLI once with a chosen provider.
//!
//! The provider comes from the database (read directly, also while the app
//! runs); nothing is switched and no live config is written. See
//! `services::launch` for how each app receives the provider.

use std::io::Write;
use std::path::PathBuf;
use std::str::FromStr;

use super::{exit, Command, Options};
use crate::app_config::AppType;
use crate::services::launch::{self, runner};

/// Parse the arguments after `run`.
pub(super) fn parse_run(rest: &[String]) -> Result<Command, String> {
    let mut app = None;
    let mut provider = None;
    let mut cwd = None;
    let mut args = Vec::new();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| -> Result<String, String> {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--app" | "-a" => app = Some(value("--app")?),
            "--provider" | "-p" => provider = Some(value("--provider")?),
            "--cwd" | "-C" => cwd = Some(value("--cwd")?),
            s if s.starts_with("--app=") => app = Some(s["--app=".len()..].to_string()),
            s if s.starts_with("--provider=") => {
                provider = Some(s["--provider=".len()..].to_string())
            }
            s if s.starts_with("--cwd=") => cwd = Some(s["--cwd=".len()..].to_string()),
            "--" => {
                args.extend(it.by_ref().cloned());
            }
            other => {
                // Everything from the first other word on goes to the CLI.
                args.push(other.to_string());
                args.extend(it.by_ref().cloned());
            }
        }
    }
    let app = app.unwrap_or_else(|| "claude".into());
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    // AG-01: without --provider, use the project's pin (`.cc-switch.toml`).
    let provider = provider
        .filter(|p| !p.trim().is_empty())
        .or_else(|| {
            let dir = cwd
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| std::env::current_dir().ok())?;
            crate::services::project_pin::pinned_provider(&dir, &app_type)
        })
        .ok_or("usage: run [--app APP] --provider <PROVIDER> [-- ARGS...] (or pin a provider in .cc-switch.toml)")?;
    if !launch::supports_app(&app_type) {
        return Err(format!(
            "run supports claude, codex, gemini and grokbuild (not {app})"
        ));
    }
    Ok(Command::Run {
        app: app_type.as_str().to_string(),
        provider,
        cwd,
        args,
    })
}

/// Resolve the provider and build the plan (database work only).
async fn plan(
    app: &AppType,
    provider: &str,
    args: &[String],
    opts: &Options,
) -> Result<launch::LaunchPlan, (i32, String)> {
    super::init_secrets();
    let direct = Options {
        direct: true,
        remote: false,
        ..opts.clone()
    };
    let state = match super::connect(&direct).await? {
        super::Backend::Direct(ctx) => ctx.state,
        super::Backend::Remote(_) => unreachable!("direct connection"),
    };
    let provider = launch::resolve_provider(&state, app, provider)
        .map_err(|e| (exit::FAILED, e.to_string()))?;
    launch::build_plan(app, &provider, args, &std::env::temp_dir())
        .map_err(|e| (exit::FAILED, e.to_string()))
}

/// Run `cmd` (a [`Command::Run`]); returns the CLI's exit code.
pub(super) fn execute(cmd: &Command, opts: &Options, err: &mut dyn Write) -> i32 {
    let Command::Run {
        app,
        provider,
        cwd,
        args,
    } = cmd
    else {
        return exit::USAGE;
    };
    let Ok(app) = AppType::from_str(app) else {
        return exit::USAGE;
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::FAILED;
        }
    };
    let plan = match runtime.block_on(plan(&app, provider, args, opts)) {
        Ok(plan) => plan,
        Err((code, msg)) => {
            let _ = writeln!(err, "error: {msg}");
            return code;
        }
    };
    drop(runtime);
    if !opts.quiet {
        let _ = writeln!(
            err,
            "cc-switch: starting {} with provider '{provider}' (live config unchanged)",
            plan.program
        );
    }
    let cwd = cwd.as_ref().map(PathBuf::from);
    match runner::run(&plan, cwd.as_deref()) {
        Ok(runner::RunOutcome::Exited(code)) => code,
        Ok(outcome @ runner::RunOutcome::Signaled(sig)) => {
            let _ = err.flush();
            runner::reraise(sig);
            outcome.exit_code()
        }
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            exit::FAILED
        }
    }
}
