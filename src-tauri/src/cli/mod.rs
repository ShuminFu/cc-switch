//! `cc-switch-cli`, the companion command line (PL-01).
//!
//! Talks to the running app over the local API (PL-02) so the window and
//! tray update immediately; when the app is closed it opens the database
//! directly and runs the very same method implementations
//! ([`crate::local_api::methods`]), so writes always go through the services
//! the GUI uses.

mod completions;
mod events;
mod format;
mod run;
mod serve;
pub mod spec;
mod ssh;
#[cfg(test)]
mod tests;

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::local_api::client::{Client, ClientError};
use crate::local_api::{self, ApiContext, NoEvents};
use crate::services::profile_link::{hook_script_cli, HookShell};

pub const BIN: &str = "cc-switch-cli";

/// Exit codes.
pub mod exit {
    pub const OK: i32 = 0;
    pub const FAILED: i32 = 1;
    pub const USAGE: i32 = 2;
    /// `--remote` was given but the app is not reachable.
    pub const UNREACHABLE: i32 = 3;
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Options {
    pub json: bool,
    pub yes: bool,
    pub quiet: bool,
    pub direct: bool,
    pub remote: bool,
    pub scope: Option<String>,
    /// `proxy stop --restore`.
    pub restore: bool,
    /// Project folder for `pin` (default: current folder).
    pub dir: Option<String>,
    /// `events --count N`.
    pub count: Option<u64>,
    /// MO-07: run on this host over ssh.
    pub ssh: Option<String>,
    pub ssh_cli: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Status,
    List {
        app: Option<String>,
    },
    Switch {
        app: String,
        provider: String,
    },
    ProfileList,
    ProfileActivate {
        profile: String,
    },
    ProxyStatus,
    /// MO-01: headless proxy service.
    ProxyServe {
        listen: Option<String>,
        data_dir: Option<String>,
        require_key: bool,
        log_level: Option<String>,
    },
    UsageToday {
        app: Option<String>,
    },
    // ---- EX-05 (local API v2) ----
    ProxyStart,
    ProxyStop,
    Budgets,
    BudgetsSave {
        file: String,
    },
    SessionCost {
        session: String,
    },
    McpList,
    McpToggle {
        server: String,
        app: String,
        enabled: bool,
    },
    PromptsList {
        app: String,
    },
    PromptsToggle {
        app: String,
        prompt: String,
        enabled: bool,
    },
    PinList,
    PinSet {
        app: String,
        provider: String,
    },
    PinRemove {
        app: String,
    },
    Events {
        names: Vec<String>,
    },
    Hook {
        shell: String,
    },
    /// OB-03: Claude Code status line (`action`: None = print, `install`,
    /// `uninstall`).
    Statusline {
        action: Option<String>,
    },
    Completions {
        shell: String,
    },
    /// AG-02: start a CLI once with a provider, without switching.
    Run {
        app: String,
        provider: String,
        cwd: Option<String>,
        args: Vec<String>,
    },
    /// Hidden: names for shell completion (`providers <app>` / `profiles`).
    Complete {
        what: String,
        app: Option<String>,
    },
}

impl Command {
    fn is_mutation(&self) -> bool {
        matches!(
            self,
            Self::Switch { .. }
                | Self::ProfileActivate { .. }
                | Self::ProxyStart
                | Self::ProxyStop
                | Self::McpToggle { .. }
                | Self::PromptsToggle { .. }
                | Self::PinSet { .. }
                | Self::PinRemove { .. }
        )
    }
}

/// Parse arguments (without the program name).
pub fn parse(args: &[String]) -> Result<(Command, Options), String> {
    let mut opts = Options::default();
    let mut pos: Vec<String> = Vec::new();
    let mut it = args.iter();
    let mut help = false;
    let mut version = false;
    while let Some(arg) = it.next() {
        // AG-02: everything after `run` belongs to `run` and the CLI it starts.
        if arg == "run" && pos.is_empty() && !help && !version {
            let rest: Vec<String> = it.by_ref().cloned().collect();
            if opts.direct && opts.remote {
                return Err("--direct and --remote cannot be combined".into());
            }
            return Ok((run::parse_run(&rest)?, opts));
        }
        // MO-01: `proxy serve` takes its own options.
        if arg == "serve" && pos == ["proxy"] && !help && !version {
            let rest: Vec<String> = it.by_ref().cloned().collect();
            return Ok((serve::parse_serve(&rest)?, opts));
        }
        match arg.as_str() {
            "--json" => opts.json = true,
            "-y" | "--yes" => opts.yes = true,
            "-q" | "--quiet" => opts.quiet = true,
            "--direct" => opts.direct = true,
            "--remote" => opts.remote = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            "--scope" => {
                opts.scope = Some(it.next().ok_or("--scope needs a value")?.clone());
            }
            s if s.starts_with("--scope=") => opts.scope = Some(s["--scope=".len()..].to_string()),
            "--restore" => opts.restore = true,
            "--dir" => opts.dir = Some(it.next().ok_or("--dir needs a value")?.clone()),
            s if s.starts_with("--dir=") => opts.dir = Some(s["--dir=".len()..].to_string()),
            "--count" => {
                let n = it.next().ok_or("--count needs a value")?;
                opts.count = Some(
                    n.parse()
                        .map_err(|_| format!("--count: not a number: {n}"))?,
                );
            }
            "--ssh" => opts.ssh = Some(it.next().ok_or("--ssh needs a host")?.clone()),
            s if s.starts_with("--ssh=") => opts.ssh = Some(s["--ssh=".len()..].to_string()),
            "--ssh-cli" => {
                opts.ssh_cli = Some(it.next().ok_or("--ssh-cli needs a path")?.clone());
            }
            s if s.starts_with("--ssh-cli=") => {
                opts.ssh_cli = Some(s["--ssh-cli=".len()..].to_string())
            }
            "--" => pos.extend(it.by_ref().cloned()),
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option: {s}")),
            _ => pos.push(arg.clone()),
        }
    }
    if opts.direct && opts.remote {
        return Err("--direct and --remote cannot be combined".into());
    }
    if version {
        return Ok((Command::Version, opts));
    }
    if help {
        return Ok((Command::Help, opts));
    }
    let p: Vec<&str> = pos.iter().map(String::as_str).collect();
    let cmd = match p.as_slice() {
        [] | ["help"] => Command::Help,
        ["version"] => Command::Version,
        ["status"] => Command::Status,
        ["list"] => Command::List { app: None },
        ["list", app] => Command::List {
            app: Some(app.to_string()),
        },
        ["switch", app, provider] => Command::Switch {
            app: app.to_string(),
            provider: provider.to_string(),
        },
        ["switch", ..] => return Err("usage: switch <APP> <PROVIDER>".into()),
        ["profile", "list"] | ["profiles"] => Command::ProfileList,
        ["profile", "activate", profile] => Command::ProfileActivate {
            profile: profile.to_string(),
        },
        ["profile", ..] => return Err("usage: profile list | profile activate <PROJECT>".into()),
        ["proxy", "status"] | ["proxy"] => Command::ProxyStatus,
        ["proxy", "start"] => Command::ProxyStart,
        ["proxy", "stop"] => Command::ProxyStop,
        ["proxy", ..] => return Err("usage: proxy status | start | stop [--restore]".into()),
        ["budgets"] | ["budgets", "list"] => Command::Budgets,
        ["budgets", "save", file] => Command::BudgetsSave {
            file: file.to_string(),
        },
        ["budgets", ..] => return Err("usage: budgets [list] | budgets save <FILE>".into()),
        ["session", "cost", session] => Command::SessionCost {
            session: session.to_string(),
        },
        ["session", ..] => return Err("usage: session cost <SESSION>".into()),
        ["mcp"] | ["mcp", "list"] => Command::McpList,
        ["mcp", action @ ("enable" | "disable"), server, app] => Command::McpToggle {
            server: server.to_string(),
            app: app.to_string(),
            enabled: *action == "enable",
        },
        ["mcp", ..] => return Err("usage: mcp list | mcp enable|disable <SERVER> <APP>".into()),
        ["prompts", "list", app] => Command::PromptsList {
            app: app.to_string(),
        },
        ["prompts", action @ ("enable" | "disable"), app, prompt] => Command::PromptsToggle {
            app: app.to_string(),
            prompt: prompt.to_string(),
            enabled: *action == "enable",
        },
        ["prompts", ..] => {
            return Err("usage: prompts list <APP> | prompts enable|disable <APP> <PROMPT>".into())
        }
        ["pin"] | ["pin", "list"] => Command::PinList,
        ["pin", "set", app, provider] => Command::PinSet {
            app: app.to_string(),
            provider: provider.to_string(),
        },
        ["pin", "remove", app] => Command::PinRemove {
            app: app.to_string(),
        },
        ["pin", ..] => {
            return Err("usage: pin list | pin set <APP> <PROVIDER> | pin remove <APP>".into())
        }
        ["events", names @ ..] => Command::Events {
            names: names.iter().map(|n| n.to_string()).collect(),
        },
        ["usage", "today"] | ["usage"] => Command::UsageToday { app: None },
        ["usage", "today", app] => Command::UsageToday {
            app: Some(app.to_string()),
        },
        ["hook", shell] => Command::Hook {
            shell: shell.to_string(),
        },
        ["statusline"] => Command::Statusline { action: None },
        ["statusline", action @ ("install" | "uninstall")] => Command::Statusline {
            action: Some(action.to_string()),
        },
        ["statusline", ..] => return Err("usage: statusline [install|uninstall]".into()),
        ["completions", shell] => Command::Completions {
            shell: shell.to_string(),
        },
        ["__complete", "providers", app] => Command::Complete {
            what: "providers".into(),
            app: Some(app.to_string()),
        },
        ["__complete", "profiles"] => Command::Complete {
            what: "profiles".into(),
            app: None,
        },
        [other, ..] => return Err(format!("unknown command: {other} (see --help)")),
    };
    Ok((cmd, opts))
}

/// Entry point of the `cc-switch-cli` binary.
pub fn main() -> ! {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args, &mut std::io::stdout(), &mut std::io::stderr());
    std::process::exit(code)
}

/// Run the CLI with `args`; returns the exit code.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let (cmd, opts) = match parse(args) {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::USAGE;
        }
    };
    match &cmd {
        Command::Help => {
            let _ = write!(out, "{}", spec::usage());
            return exit::OK;
        }
        Command::Version => {
            let _ = writeln!(out, "{BIN} {}", env!("CARGO_PKG_VERSION"));
            return exit::OK;
        }
        Command::Hook { shell } => {
            return match HookShell::parse(shell) {
                Ok(shell) => {
                    let _ = write!(out, "{}", hook_script_cli(shell, &self_path()));
                    exit::OK
                }
                Err(e) => {
                    let _ = writeln!(err, "error: {e}");
                    exit::USAGE
                }
            };
        }
        Command::Statusline { action } => return statusline(action.as_deref(), &opts, out, err),
        Command::Completions { shell } => {
            return match completions::script(shell) {
                Some(script) => {
                    let _ = write!(out, "{script}");
                    exit::OK
                }
                None => {
                    let _ = writeln!(err, "error: unsupported shell: {shell}");
                    exit::USAGE
                }
            };
        }
        _ => {}
    }
    if let Some(host) = opts.ssh.clone() {
        return ssh::execute(&host, &cmd, &opts, args, out, err);
    }
    if matches!(cmd, Command::Run { .. }) {
        return run::execute(&cmd, &opts, err);
    }
    if matches!(cmd, Command::ProxyServe { .. }) {
        return serve::execute(&cmd, &opts, out, err);
    }
    if cmd.is_mutation() && !opts.yes && !confirm(&cmd, &opts, err) {
        return exit::USAGE;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return exit::FAILED;
        }
    };
    runtime.block_on(execute(cmd, opts, out, err))
}

/// OB-03: print the status line (fast path: no runtime, no local API, the
/// database read-only) or install / remove it.
fn statusline(
    action: Option<&str>,
    opts: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    use crate::services::statusline;
    let result = match action {
        None => {
            let mut input = String::new();
            if !std::io::stdin().is_terminal() {
                let _ = std::io::Read::read_to_string(&mut std::io::stdin(), &mut input);
            }
            let _ = writeln!(out, "{}", statusline::run(&input));
            return exit::OK;
        }
        Some("install") => statusline::install(&statusline::command_for(&self_path())),
        Some(_) => statusline::uninstall(),
    };
    match result {
        Ok(info) => {
            if opts.json {
                let _ = writeln!(out, "{}", json!(info));
            } else if !opts.quiet {
                let _ = writeln!(
                    out,
                    "{}",
                    if info.installed {
                        format!("status line installed: {}", info.command)
                    } else {
                        "status line removed".to_string()
                    }
                );
            }
            exit::OK
        }
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            exit::FAILED
        }
    }
}

/// The CLI's own path, embedded in the generated hook.
fn self_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| std::fs::canonicalize(&p).unwrap_or(p))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| BIN.to_string())
}

/// Ask on the terminal; refuse when not interactive.
fn confirm(cmd: &Command, opts: &Options, err: &mut dyn Write) -> bool {
    let question = match cmd {
        Command::Switch { app, provider } => format!("Switch {app} to '{provider}'?"),
        Command::ProfileActivate { profile } => format!(
            "Activate project '{profile}' ({})?",
            opts.scope.as_deref().unwrap_or("claude")
        ),
        Command::ProxyStart => "Start the local proxy?".to_string(),
        Command::ProxyStop if opts.restore => {
            "Stop the local proxy and restore the live configs?".to_string()
        }
        Command::ProxyStop => "Stop the local proxy?".to_string(),
        Command::McpToggle {
            server,
            app,
            enabled,
        } => format!(
            "{} MCP server '{server}' for {app}?",
            if *enabled { "Enable" } else { "Disable" }
        ),
        Command::PromptsToggle {
            app,
            prompt,
            enabled,
        } => format!(
            "{} {app} prompt '{prompt}'?",
            if *enabled { "Enable" } else { "Disable" }
        ),
        Command::PinSet { app, provider } => {
            format!("Pin {app} to '{provider}' in {}?", pin_dir(opts))
        }
        Command::PinRemove { app } => format!("Remove the {app} pin in {}?", pin_dir(opts)),
        _ => return true,
    };
    if !std::io::stdin().is_terminal() {
        let _ = writeln!(err, "error: not a terminal; pass --yes to confirm");
        return false;
    }
    let _ = write!(err, "{question} [y/N] ");
    let _ = err.flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Project folder of the `pin` commands.
fn pin_dir(opts: &Options) -> String {
    opts.dir.clone().unwrap_or_else(|| {
        std::env::current_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|_| ".".into())
    })
}

enum Backend {
    Remote(Box<Client>),
    Direct(ApiContext),
}

/// A failed command: the message, and the `AppError` code when known
/// (kept across `--ssh`, MO-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    pub code: Option<String>,
    pub message: String,
}

impl From<String> for CliError {
    fn from(message: String) -> Self {
        Self {
            code: None,
            message,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Print an error: `error: …` for people, a JSON object with `--json`.
pub(crate) fn print_error(err: &mut dyn Write, opts: &Options, e: &CliError, exit_code: i32) {
    if opts.json {
        let _ = writeln!(
            err,
            "{}",
            json!({"error": {"code": e.code, "message": e.message, "exit": exit_code}})
        );
    } else {
        let _ = writeln!(err, "error: {e}");
    }
}

impl Backend {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, CliError> {
        match self {
            Self::Remote(client) => client.call(method, params).await.map_err(|e| {
                let code = match &e {
                    ClientError::Rpc { app_code, .. } => app_code.clone(),
                    _ => None,
                };
                CliError {
                    code,
                    message: e.to_string(),
                }
            }),
            Self::Direct(ctx) => {
                local_api::dispatch(ctx, method, params)
                    .await
                    .map_err(|e| match e {
                        local_api::methods::MethodError::NotFound => {
                            CliError::from(format!("unknown method {method}"))
                        }
                        local_api::methods::MethodError::App(e) => CliError {
                            code: Some(e.code().to_string()),
                            message: e.to_string(),
                        },
                    })
            }
        }
    }

    fn is_remote(&self) -> bool {
        matches!(self, Self::Remote(_))
    }
}

/// Secrets resolve through the keychain like in the app. Test homes never
/// touch the real keychain.
pub(crate) fn init_secrets() {
    if std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
        crate::secrets::install(Err("test home".into()), false);
    } else {
        crate::secrets::init_from_settings_file_without_probe();
    }
}

async fn connect(opts: &Options) -> Result<Backend, (i32, String)> {
    let discovery = local_api::read_discovery_at(&local_api::discovery_path());
    if !opts.direct {
        if let Some(d) = &discovery {
            match Client::connect(d).await {
                Ok(client) => return Ok(Backend::Remote(Box::new(client))),
                Err(ClientError::Unauthorized(m)) => {
                    return Err((exit::FAILED, format!("local API rejected the token: {m}")))
                }
                Err(_) => {}
            }
        }
        if opts.remote {
            return Err((exit::UNREACHABLE, "CC Switch is not running".into()));
        }
    }
    // The app may keep its database in a custom folder (Settings → data dir).
    if let Some(dir) = discovery.map(|d| PathBuf::from(d.data_dir)) {
        if dir.join("cc-switch.db").is_file() && !crate::portable::is_portable() {
            crate::app_store::set_app_config_dir_override(Some(dir));
        }
    }
    let db_path = crate::config::get_app_config_dir().join("cc-switch.db");
    if !db_path.is_file() {
        return Err((
            exit::FAILED,
            format!(
                "no CC Switch database at {} (start CC Switch once first)",
                db_path.display()
            ),
        ));
    }
    let db = crate::database::Database::init().map_err(|e| (exit::FAILED, e.to_string()))?;
    let state = crate::store::AppState::new(Arc::new(db));
    Ok(Backend::Direct(ApiContext {
        state,
        events: Arc::new(NoEvents),
    }))
}

async fn execute(cmd: Command, opts: Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    init_secrets();
    let mut backend = match connect(&opts).await {
        Ok(b) => b,
        Err((code, msg)) => {
            print_error(err, &opts, &CliError::from(msg), code);
            return code;
        }
    };
    if !backend.is_remote() && !opts.quiet && cmd.is_mutation() {
        let _ = writeln!(
            err,
            "note: CC Switch is not running; changing the database directly"
        );
    }
    if let Command::Events { names } = &cmd {
        return events::watch(&mut backend, names, &opts, out, err).await;
    }
    let result = run_command(&mut backend, &cmd, &opts).await;
    match result {
        Ok(value) if matches!(cmd, Command::Complete { .. }) => {
            for name in value.as_array().into_iter().flatten() {
                let _ = writeln!(out, "{}", name.as_str().unwrap_or_default());
            }
            exit::OK
        }
        Ok(value) => {
            if opts.json {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                );
            } else if !opts.quiet {
                let _ = write!(out, "{}", format::human(&cmd, &value, backend.is_remote()));
            }
            exit::OK
        }
        Err(e) => {
            print_error(err, &opts, &e, exit::FAILED);
            exit::FAILED
        }
    }
}

async fn run_command(
    backend: &mut Backend,
    cmd: &Command,
    opts: &Options,
) -> Result<Value, CliError> {
    match cmd {
        Command::Status => {
            let mut info = backend.call("app.info", json!({})).await?;
            if let Some(obj) = info.as_object_mut() {
                obj.insert("running".into(), json!(backend.is_remote()));
            }
            Ok(info)
        }
        Command::List { app: Some(app) } => {
            let v = backend
                .call("providers.list", json!({ "app": app }))
                .await?;
            Ok(json!([v]))
        }
        Command::List { app: None } => {
            let apps = backend.call("apps.list", json!({})).await?;
            let mut all = Vec::new();
            for app in apps.as_array().into_iter().flatten() {
                let id = app.get("id").and_then(Value::as_str).unwrap_or_default();
                let v = backend.call("providers.list", json!({ "app": id })).await?;
                if v.get("providers")
                    .and_then(Value::as_array)
                    .is_some_and(|p| !p.is_empty())
                {
                    all.push(v);
                }
            }
            Ok(Value::Array(all))
        }
        Command::Switch { app, provider } => {
            backend
                .call(
                    "providers.switch",
                    json!({ "app": app, "provider": provider }),
                )
                .await
        }
        Command::ProfileList => backend.call("profiles.list", json!({})).await,
        Command::ProfileActivate { profile } => {
            backend
                .call(
                    "profiles.activate",
                    json!({
                        "profile": profile,
                        "scope": opts.scope,
                        "cwd": std::env::current_dir().ok().map(|d| d.display().to_string()),
                    }),
                )
                .await
        }
        Command::ProxyStatus => backend.call("proxy.status", json!({})).await,
        Command::UsageToday { app } => backend.call("usage.today", json!({ "app": app })).await,
        Command::ProxyStart => backend.call("proxy.start", json!({})).await,
        Command::ProxyStop => {
            backend
                .call("proxy.stop", json!({ "restore": opts.restore }))
                .await
        }
        Command::Budgets => backend.call("budgets.list", json!({})).await,
        Command::BudgetsSave { file } => {
            let text =
                std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
            let budgets: Value =
                serde_json::from_str(&text).map_err(|e| format!("{file}: invalid JSON: {e}"))?;
            backend
                .call("budgets.save", json!({ "budgets": budgets }))
                .await
        }
        Command::SessionCost { session } => {
            backend
                .call("sessions.cost", json!({ "sessionId": session }))
                .await
        }
        Command::McpList => backend.call("mcp.list", json!({})).await,
        Command::McpToggle {
            server,
            app,
            enabled,
        } => {
            backend
                .call(
                    "mcp.toggle",
                    json!({ "server": server, "app": app, "enabled": enabled }),
                )
                .await
        }
        Command::PromptsList { app } => backend.call("prompts.list", json!({ "app": app })).await,
        Command::PromptsToggle {
            app,
            prompt,
            enabled,
        } => {
            backend
                .call(
                    "prompts.enable",
                    json!({ "app": app, "prompt": prompt, "enabled": enabled }),
                )
                .await
        }
        Command::PinList => {
            backend
                .call("pins.list", json!({ "dir": pin_dir(opts) }))
                .await
        }
        Command::PinSet { app, provider } => {
            backend
                .call(
                    "pins.set",
                    json!({ "dir": pin_dir(opts), "app": app, "provider": provider }),
                )
                .await
        }
        Command::PinRemove { app } => {
            backend
                .call("pins.remove", json!({ "dir": pin_dir(opts), "app": app }))
                .await
        }
        Command::Complete { what, app } => {
            let (value, key) = if what == "profiles" {
                (backend.call("profiles.list", json!({})).await?, "profiles")
            } else {
                let app = app.clone().unwrap_or_default();
                (
                    backend
                        .call("providers.list", json!({ "app": app }))
                        .await?,
                    "providers",
                )
            };
            Ok(Value::Array(
                value
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.get("name").cloned())
                    .collect(),
            ))
        }
        Command::Help
        | Command::Version
        | Command::Hook { .. }
        | Command::Statusline { .. }
        | Command::Completions { .. }
        | Command::Events { .. }
        | Command::ProxyServe { .. }
        | Command::Run { .. } => Ok(Value::Null),
    }
}
