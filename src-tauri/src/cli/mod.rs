//! `cc-switch` command-line companion (CCS-718).
//!
//! **Shape.** The CLI is a mode of the app binary, not a second `[[bin]]`:
//! `cc-switch list`, `cc-switch use <provider>`, … (or `cc-switch --cli
//! <command>`). One binary means one release artifact to build, sign and
//! notarize, the CLI can never drift from the app version that owns the
//! database schema, and every service is reused as is. The first argument
//! decides: a known subcommand (or `--cli`) runs the CLI and exits before
//! any window, tray or single-instance plugin starts; anything else
//! (including `ccswitch://` deep links) starts the GUI as before. On
//! Windows, where release builds use the GUI subsystem, the CLI attaches to
//! the parent console for its output.
//!
//! **Coherence with a running app.** When the app is open it serves a local
//! socket (see [`ipc`]); the CLI sends its request there so the app's
//! caches, tray and windows update immediately (the same events as a tray
//! switch). When no app answers, the CLI opens the database itself and runs
//! the same services directly ([`ops`]). `--direct` forces that mode, and
//! is refused while the app (or another direct CLI) holds the process lock
//! ([`process_lock`], CCS-1022).

pub mod hook;
pub mod ipc;
pub mod ops;
pub mod process_lock;
mod render;

pub use hook::shell_kind;

use std::sync::Arc;

use serde_json::Value;

use ops::{AsyncRunner, NoNotifier, Request, StateHandler};

/// First arguments that select CLI mode.
const SUBCOMMANDS: &[&str] = &[
    "list",
    "use",
    "status",
    "proxy",
    "profile",
    "export",
    "history",
    "revert",
    "bind",
    "sync",
    "backup",
    "mcp",
    "hook",
    "env",
    "completions",
    "help",
    "version",
];

const USAGE: &str = "\
cc-switch — switch providers of Claude Code, Codex, Gemini CLI and more

USAGE:
    cc-switch <command> [options]
    cc-switch --cli <command> [options]

COMMANDS:
    list [--app <app>]             List providers (* marks the current one)
    use <provider> [--app <app>] [--dry-run]
                                   Switch to a provider (id or name); --dry-run
                                   shows what would be written (keys masked)
    status                         Current provider per app and proxy state
    proxy start|stop               Start or stop the local routing proxy
    profile list                   List profiles
    profile use <name> [--app <app>]
                                   Apply a profile (scope: claude, claude-desktop, codex)
    export [<file>]                Export the database as SQL
    history [--app <app>]          Switch history, newest first
    revert <id> [--before|--after] Undo a history entry or group (default:
                                   back to the state before it)
    bind <path> --app <app> --provider <provider> --mode local|auto
         [--exclude-from-git]      Bind a project directory to a provider
    sync push [--force]|pull|status
                                   Upload to / download from the sync remote
    backup now|list                Create a database backup / list backups
    mcp health                     Check every MCP server
    hook bash|zsh|fish|pwsh        Print a shell hook that switches to the
                                   provider bound to the current directory
    env --cwd <dir> [--shell <shell>]
                                   Switch the apps bound to <dir> (used by
                                   the shell hook)
    completions <bash|zsh|fish|powershell>
                                   Print a shell completion script
    help, version

OPTIONS:
    --app <app>    claude (default), claude-desktop, codex, gemini, grokbuild,
                   opencode, openclaw, hermes
    --json         Machine-readable output
    --direct       Do not talk to a running app; use the database directly
    --ids          (list) print provider ids only

When the app is running, commands go through it so its window and tray
update at once; otherwise the database is used directly.
";

/// Parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub command: Command,
    pub json: bool,
    pub direct: bool,
    pub ids_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Completions(String),
    /// Print the shell hook (CCS-1302).
    Hook(String),
    Run(Request),
}

/// True when `args` (without the program name) should run the CLI.
pub fn is_cli_invocation(args: &[String]) -> bool {
    match args.first().map(String::as_str) {
        Some("--cli") => true,
        Some("--help" | "-h" | "--version" | "-V") => true,
        Some(first) => SUBCOMMANDS.contains(&first),
        None => false,
    }
}

/// Parse the arguments after the program name.
pub fn parse(args: &[String]) -> Result<Invocation, String> {
    let mut positional = Vec::new();
    let mut app: Option<String> = None;
    let mut json = false;
    let mut direct = false;
    let mut ids_only = false;
    let mut flags = Flags::default();
    let mut iter = args.iter().peekable();
    while let Some(arg) = iter.next() {
        if let Some(name) = VALUE_OPTIONS
            .iter()
            .find(|name| arg == *name || arg.starts_with(&format!("{name}=")))
        {
            let value = match arg.split_once('=') {
                Some((_, value)) => value.to_string(),
                None => iter
                    .next()
                    .ok_or_else(|| format!("{name} needs a value"))?
                    .to_string(),
            };
            flags.values.insert(name, value);
            continue;
        }
        match arg.as_str() {
            "--cli" => {}
            "--json" => json = true,
            "--direct" => direct = true,
            "--ids" => ids_only = true,
            "--dry-run" => flags.dry_run = true,
            "--before" => flags.before = true,
            "--after" => flags.after = true,
            "--force" => flags.force = true,
            "--exclude-from-git" => flags.exclude_from_git = true,
            "--help" | "-h" => positional.insert(0, "help".to_string()),
            "--version" | "-V" => positional.insert(0, "version".to_string()),
            "--app" | "-a" => {
                app = Some(iter.next().ok_or("--app needs a value")?.to_string());
            }
            other if other.starts_with("--app=") => {
                app = Some(other["--app=".len()..].to_string());
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(format!("Unknown option: {other}"));
            }
            other => positional.push(other.to_string()),
        }
    }
    let mut pos = positional.iter().map(String::as_str);
    let app_or = |default: &str| app.clone().unwrap_or_else(|| default.to_string());
    let command = match pos.next() {
        None | Some("help") => Command::Help,
        Some("version") => Command::Version,
        Some("completions") => Command::Completions(
            pos.next()
                .ok_or("completions needs a shell: bash, zsh, fish or powershell")?
                .to_string(),
        ),
        Some("list") => Command::Run(Request::List { app: app.clone() }),
        Some("use") => {
            let provider = pos
                .next()
                .ok_or("use needs a provider id or name")?
                .to_string();
            if flags.dry_run {
                Command::Run(Request::Preview {
                    app: app_or("claude"),
                    provider,
                })
            } else {
                Command::Run(Request::Use {
                    app: app_or("claude"),
                    provider,
                })
            }
        }
        Some("history") => Command::Run(Request::History { app: app.clone() }),
        Some("revert") => {
            if flags.before && flags.after {
                return Err("revert takes --before or --after, not both".into());
            }
            Command::Run(Request::Revert {
                id: pos
                    .next()
                    .ok_or("revert needs a history entry or group id")?
                    .to_string(),
                after: flags.after,
            })
        }
        Some("bind") => {
            let raw = pos.next().ok_or("bind needs a project directory")?;
            let cwd = std::env::current_dir()
                .map_err(|e| format!("Cannot resolve the current directory: {e}"))?;
            Command::Run(Request::Bind {
                path: resolve_against(raw, &cwd),
                app: app_or("claude"),
                provider: flags
                    .value("--provider")
                    .ok_or("bind needs --provider <provider>")?,
                mode: flags
                    .value("--mode")
                    .ok_or("bind needs --mode local|auto")?,
                exclude_from_git: flags.exclude_from_git,
            })
        }
        Some("sync") => match pos.next() {
            Some("push") => Command::Run(Request::SyncPush { force: flags.force }),
            Some("pull") => Command::Run(Request::SyncPull),
            Some("status") | None => Command::Run(Request::SyncStatus),
            Some(other) => return Err(format!("Unknown sync command: {other}")),
        },
        Some("backup") => match pos.next() {
            Some("now") => Command::Run(Request::BackupNow),
            Some("list") | None => Command::Run(Request::BackupList),
            Some(other) => return Err(format!("Unknown backup command: {other}")),
        },
        Some("mcp") => match pos.next() {
            Some("health") | None => Command::Run(Request::McpHealth),
            Some(other) => return Err(format!("Unknown mcp command: {other}")),
        },
        Some("hook") => Command::Hook(
            pos.next()
                .ok_or("hook needs a shell: bash, zsh, fish or pwsh")?
                .to_string(),
        ),
        Some("env") => {
            let cwd = std::env::current_dir()
                .map_err(|e| format!("Cannot resolve the current directory: {e}"))?;
            let dir = flags
                .value("--cwd")
                .map(|raw| resolve_against(&raw, &cwd))
                .unwrap_or_else(|| cwd.display().to_string());
            let shell = flags.value("--shell");
            if let Some(shell) = shell.as_deref() {
                shell_kind(shell)?;
            }
            Command::Run(Request::Env { cwd: dir, shell })
        }
        Some("status") => Command::Run(Request::Status),
        Some("proxy") => match pos.next() {
            Some("start") => Command::Run(Request::ProxyStart),
            Some("stop") => Command::Run(Request::ProxyStop),
            _ => return Err("usage: cc-switch proxy start|stop".into()),
        },
        Some("profile") => match pos.next() {
            Some("list") | None => Command::Run(Request::ProfileList),
            Some("use") => Command::Run(Request::ProfileUse {
                app: app_or("claude"),
                name: pos
                    .next()
                    .ok_or("profile use needs a profile name")?
                    .to_string(),
            }),
            Some(other) => return Err(format!("Unknown profile command: {other}")),
        },
        Some("export") => {
            let raw = pos.next().map(str::to_string).unwrap_or_else(|| {
                format!(
                    "cc-switch-export-{}.sql",
                    chrono::Local::now().format("%Y%m%d_%H%M%S")
                )
            });
            let cwd = std::env::current_dir()
                .map_err(|e| format!("Cannot resolve the current directory: {e}"))?;
            Command::Run(Request::Export {
                path: resolve_against(&raw, &cwd),
            })
        }
        Some(other) => return Err(format!("Unknown command: {other}\n\n{USAGE}")),
    };
    if pos.next().is_some() {
        return Err(format!("Too many arguments\n\n{USAGE}"));
    }
    Ok(Invocation {
        command,
        json,
        direct,
        ids_only,
    })
}

/// Options that take a value.
const VALUE_OPTIONS: &[&str] = &["--provider", "--mode", "--cwd", "--shell"];

/// Command-specific options.
#[derive(Default)]
struct Flags {
    dry_run: bool,
    before: bool,
    after: bool,
    force: bool,
    exclude_from_git: bool,
    values: std::collections::HashMap<&'static str, String>,
}

impl Flags {
    fn value(&self, name: &str) -> Option<String> {
        self.values.get(name).cloned()
    }
}

/// `raw` as an absolute path, relative to the shell's directory `cwd`
/// (CCS-1023): a running app would otherwise resolve it against its own
/// working directory.
pub fn resolve_against(raw: &str, cwd: &std::path::Path) -> String {
    let path = std::path::Path::new(raw);
    if path.is_absolute() {
        raw.to_string()
    } else {
        cwd.join(path).display().to_string()
    }
}

/// Shell completion script for `shell`.
pub fn completion_script(shell: &str) -> Result<String, String> {
    let commands = "list use status proxy profile export history revert bind sync backup mcp hook env completions help version";
    let apps = "claude claude-desktop codex gemini grokbuild opencode openclaw hermes";
    match shell {
        "bash" => Ok(format!(
            r#"# cc-switch bash completion
_cc_switch() {{
    local cur prev app i
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"
    app=claude
    for ((i=1; i<COMP_CWORD; i++)); do
        [[ "${{COMP_WORDS[i]}}" == "--app" ]] && app="${{COMP_WORDS[i+1]}}"
    done
    case "$prev" in
        --app) COMPREPLY=($(compgen -W "{apps}" -- "$cur")); return ;;
        use) if [[ "${{COMP_WORDS[1]}}" == "use" ]]; then
                COMPREPLY=($(compgen -W "$(cc-switch list --ids --app "$app" 2>/dev/null)" -- "$cur")); return
             fi
             COMPREPLY=($(compgen -W "$(cc-switch profile list --ids 2>/dev/null)" -- "$cur")); return ;;
        proxy) COMPREPLY=($(compgen -W "start stop" -- "$cur")); return ;;
        profile) COMPREPLY=($(compgen -W "list use" -- "$cur")); return ;;
        completions) COMPREPLY=($(compgen -W "bash zsh fish powershell" -- "$cur")); return ;;
    esac
    if [[ $COMP_CWORD -eq 1 ]]; then
        COMPREPLY=($(compgen -W "{commands}" -- "$cur"))
    else
        COMPREPLY=($(compgen -W "--app --json --direct" -- "$cur"))
    fi
}}
complete -F _cc_switch cc-switch
"#
        )),
        "zsh" => Ok(format!(
            r#"#compdef cc-switch
# cc-switch zsh completion
_cc_switch() {{
    local app=claude
    local -i i
    for ((i=2; i<CURRENT; i++)); do
        [[ "${{words[i]}}" == "--app" ]] && app="${{words[i+1]}}"
    done
    case "${{words[CURRENT-1]}}" in
        --app) compadd {apps}; return ;;
        use)
            if [[ "${{words[2]}}" == "use" ]]; then
                compadd ${{(f)"$(cc-switch list --ids --app $app 2>/dev/null)"}}
            else
                compadd ${{(f)"$(cc-switch profile list --ids 2>/dev/null)"}}
            fi
            return ;;
        proxy) compadd start stop; return ;;
        profile) compadd list use; return ;;
        completions) compadd bash zsh fish powershell; return ;;
    esac
    if (( CURRENT == 2 )); then
        compadd {commands}
    else
        compadd -- --app --json --direct
    fi
}}
compdef _cc_switch cc-switch
"#
        )),
        "fish" => Ok(format!(
            r#"# cc-switch fish completion
complete -c cc-switch -f
complete -c cc-switch -n "__fish_use_subcommand" -a "{commands}"
complete -c cc-switch -l app -x -a "{apps}"
complete -c cc-switch -l json
complete -c cc-switch -l direct
complete -c cc-switch -n "__fish_seen_subcommand_from proxy" -a "start stop"
complete -c cc-switch -n "__fish_seen_subcommand_from profile" -a "list use"
complete -c cc-switch -n "__fish_seen_subcommand_from completions" -a "bash zsh fish powershell"
complete -c cc-switch -n "__fish_seen_subcommand_from use; and not __fish_seen_subcommand_from profile" -a "(cc-switch list --ids 2>/dev/null)"
"#
        )),
        "powershell" => Ok(format!(
            r#"# cc-switch PowerShell completion
Register-ArgumentCompleter -Native -CommandName cc-switch -ScriptBlock {{
    param($wordToComplete, $commandAst, $cursorPosition)
    $words = $commandAst.CommandElements | ForEach-Object {{ $_.ToString() }}
    $prev = if ($words.Count -ge 2) {{ $words[-1] }} else {{ '' }}
    if ($wordToComplete -ne '') {{ $prev = if ($words.Count -ge 3) {{ $words[-2] }} else {{ '' }} }}
    $candidates = switch ($prev) {{
        '--app' {{ '{apps}'.Split(' ') }}
        'use' {{ & cc-switch list --ids 2>$null }}
        'proxy' {{ 'start', 'stop' }}
        'profile' {{ 'list', 'use' }}
        'completions' {{ 'bash', 'zsh', 'fish', 'powershell' }}
        default {{ if ($words.Count -le 2) {{ '{commands}'.Split(' ') }} else {{ '--app', '--json', '--direct' }} }}
    }}
    $candidates | Where-Object {{ $_ -like "$wordToComplete*" }} |
        ForEach-Object {{ [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_) }}
}}
"#
        )),
        other => Err(format!(
            "Unsupported shell: {other} (bash, zsh, fish, powershell)"
        )),
    }
}

/// Human-readable output of a request's result.
pub fn render(request: &Request, value: &Value, ids_only: bool) -> String {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match request {
        Request::List { .. } | Request::ProfileList if ids_only => value
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|r| s(r, "id"))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default(),
        Request::List { .. } => {
            let mut out = String::new();
            let mut last_app = String::new();
            for row in value.as_array().into_iter().flatten() {
                let app = s(row, "app");
                if app != last_app {
                    out.push_str(&format!("{app}:\n"));
                    last_app = app;
                }
                let mark = if row.get("current").and_then(Value::as_bool) == Some(true) {
                    "*"
                } else {
                    " "
                };
                out.push_str(&format!(
                    "  {mark} {}  ({})\n",
                    s(row, "name"),
                    s(row, "id")
                ));
            }
            if out.is_empty() {
                out.push_str("No providers.\n");
            }
            out.trim_end().to_string()
        }
        Request::Use { .. } => {
            let mut out = format!(
                "Switched {} to {} ({})",
                s(value, "app"),
                s(value, "name"),
                s(value, "id")
            );
            for w in value["warnings"].as_array().into_iter().flatten() {
                out.push_str(&format!("\nwarning: {}", w.as_str().unwrap_or_default()));
            }
            out
        }
        Request::Status => {
            let mut out = String::new();
            for app in value["apps"].as_array().into_iter().flatten() {
                let current = match (app["currentName"].as_str(), app["currentId"].as_str()) {
                    (Some(name), Some(id)) => format!("{name} ({id})"),
                    (None, Some(id)) => id.to_string(),
                    _ => "-".to_string(),
                };
                out.push_str(&format!("{:<15} {current}\n", s(app, "app")));
            }
            let proxy = &value["proxy"];
            if proxy["running"].as_bool() == Some(true) {
                out.push_str(&format!(
                    "proxy           running on {}:{}",
                    s(proxy, "address"),
                    proxy["port"]
                ));
            } else {
                out.push_str("proxy           stopped");
            }
            out
        }
        Request::ProxyStart => {
            format!("Proxy running on {}:{}", s(value, "address"), value["port"])
        }
        Request::ProxyStop => "Proxy stopped".to_string(),
        Request::ProfileList => value
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| format!("{}  ({})", s(p, "name"), s(p, "id")))
            .collect::<Vec<_>>()
            .join("\n"),
        Request::ProfileUse { .. } => format!("Applied profile {}", s(value, "name")),
        Request::Export { .. } => format!("Exported to {}", s(value, "path")),
        Request::Ping => "pong".to_string(),
        _ => render::render_more(request, value),
    }
}

/// The cross-process lock direct mode runs under (CCS-1022); refused while
/// the app holds it.
fn direct_lock() -> Result<process_lock::ProcessLock, String> {
    match process_lock::try_acquire() {
        Ok(Some(lock)) => Ok(lock),
        Ok(None) => Err(process_lock::held_elsewhere_message()),
        Err(e) => Err(format!(
            "Cannot take {}: {e}",
            process_lock::lock_path().display()
        )),
    }
}

/// Open the database without any GUI (direct mode).
fn open_direct() -> Result<StateHandler, String> {
    let db_path = crate::config::get_app_config_dir().join("cc-switch.db");
    if let Ok(Some(version)) =
        crate::database::Database::stored_user_version_exceeds_supported(&db_path)
    {
        return Err(format!(
            "The database (schema {version}) is newer than this cc-switch supports; update the app"
        ));
    }
    let db = crate::database::Database::init().map_err(|e| e.to_string())?;
    crate::database::provider_keys::configure_from_settings(&db);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    Ok(StateHandler {
        state: crate::store::AppState::new(Arc::new(db)),
        notifier: Arc::new(NoNotifier),
        runner: AsyncRunner::Tokio(Arc::new(runtime)),
    })
}

/// Run a parsed invocation; returns the process exit code. Output goes to
/// `out` / `err` so tests can capture it.
pub fn run(
    invocation: Invocation,
    out: &mut dyn std::io::Write,
    err: &mut dyn std::io::Write,
) -> i32 {
    let request = match invocation.command {
        Command::Help => {
            let _ = write!(out, "{USAGE}");
            return 0;
        }
        Command::Version => {
            let _ = writeln!(out, "cc-switch {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Command::Hook(shell) => {
            return match hook::script(&shell) {
                Ok(script) => {
                    let _ = write!(out, "{script}");
                    0
                }
                Err(e) => {
                    let _ = writeln!(err, "{e}");
                    2
                }
            };
        }
        Command::Completions(shell) => {
            return match completion_script(&shell) {
                Ok(script) => {
                    let _ = write!(out, "{script}");
                    0
                }
                Err(e) => {
                    let _ = writeln!(err, "{e}");
                    2
                }
            };
        }
        Command::Run(request) => request,
    };

    let mut via_app = false;
    let result = if invocation.direct {
        Err(ipc::ClientError::NotRunning)
    } else {
        ipc::send(&request)
    };
    let result = match result {
        Ok(value) => {
            via_app = true;
            Ok(value)
        }
        Err(ipc::ClientError::Remote(e)) => Err(e),
        Err(ipc::ClientError::Io(e)) => Err(format!("Talking to the running app failed: {e}")),
        Err(ipc::ClientError::NotRunning) => {
            match direct_lock().and_then(|lock| open_direct().map(|handler| (lock, handler))) {
                Ok((_lock, handler)) => {
                    let result = handler.handle(request.clone());
                    if result.is_ok() && request == Request::ProxyStart {
                        // Without the app the proxy lives in this process.
                        let value = result.as_ref().ok().cloned().unwrap_or(Value::Null);
                        let _ = writeln!(out, "{}", render(&request, &value, false));
                        let _ = writeln!(out, "No cc-switch app is running: serving the proxy from this terminal. Press Ctrl+C to stop.");
                        let _ = out.flush();
                        loop {
                            std::thread::park();
                        }
                    }
                    result
                }
                Err(e) => Err(e),
            }
        }
    };
    match result {
        Ok(value) => {
            if invocation.json {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                );
            } else {
                let text = render(&request, &value, invocation.ids_only);
                if !text.is_empty() {
                    let _ = writeln!(out, "{text}");
                }
            }
            log::debug!("cli request handled (via app: {via_app})");
            0
        }
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            1
        }
    }
}

#[cfg(windows)]
fn attach_parent_console() {
    // Release builds use the GUI subsystem; borrow the terminal's console so
    // stdout/stderr reach it. Fails harmlessly when there is none.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// Entry point used by `main`: `Some(exit code)` when the arguments select
/// the CLI, `None` to start the GUI.
pub fn maybe_run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !is_cli_invocation(&args) {
        return None;
    }
    #[cfg(windows)]
    attach_parent_console();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let code = match parse(&args) {
        Ok(invocation) => run(invocation, &mut stdout.lock(), &mut stderr.lock()),
        Err(e) => {
            eprintln!("{e}");
            2
        }
    };
    Some(code)
}

/// Serve CLI requests from the running app (called from `setup`).
pub fn start_app_server(app: tauri::AppHandle) {
    use tauri::Manager;
    // Direct-mode CLIs stay out while the app runs (CCS-1022).
    process_lock::hold_for_app();
    let Some(state) = app.try_state::<crate::store::AppState>() else {
        return;
    };
    let handler = Arc::new(StateHandler {
        state: state.inner().shared_handle(),
        notifier: Arc::new(AppNotifier { app: app.clone() }),
        runner: AsyncRunner::Tauri,
    });
    match ipc::serve(Arc::new(move |req| handler.handle(req))) {
        Ok(server) => {
            log::info!("CLI socket listening on {}", server.addr);
            app.manage(CliServer(server));
        }
        Err(e) => log::warn!("CLI socket unavailable: {e}"),
    }
}

/// Keeps the server for shutdown.
pub struct CliServer(pub ipc::Server);

/// Stop the server and remove the endpoint file (on exit).
pub fn stop_app_server(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(server) = app.try_state::<CliServer>() {
        server.0.stop();
    }
}

/// Emits the events a tray switch adds to the post-switch hook (which
/// already emitted provider-switched and rebuilt the tray menu, CCS-1201).
struct AppNotifier {
    app: tauri::AppHandle,
}

impl ops::Notifier for AppNotifier {
    fn provider_switched(
        &self,
        app_type: &crate::app_config::AppType,
        provider_id: &str,
        proxy_enabled: bool,
    ) {
        use tauri::Emitter;
        let payload = crate::ui_events::ProxyFlagsChangedPayload {
            app_type: app_type.clone(),
            proxy_enabled,
            auto_failover_enabled: false,
            provider_id: provider_id.to_string(),
        };
        if let Err(e) = self.app.emit("proxy-flags-changed", payload) {
            log::error!("emit proxy-flags-changed failed: {e}");
        }
    }

    fn profile_applied(&self, profile_id: &str, scope: crate::services::profile::ProfileScope) {
        use tauri::Manager;
        if let Some(state) = self.app.try_state::<crate::store::AppState>() {
            crate::commands::emit_profile_apply_events(&self.app, state.inner(), profile_id, scope);
        }
    }

    fn data_changed(&self) {
        crate::services::sync_auto::emit_remote_merged();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_known_subcommands_select_the_cli() {
        assert!(is_cli_invocation(&args(&["list"])));
        assert!(is_cli_invocation(&args(&["--cli", "status"])));
        assert!(is_cli_invocation(&args(&["--help"])));
        assert!(!is_cli_invocation(&args(&[])));
        assert!(!is_cli_invocation(&args(&[
            "ccswitch://v1/import?resource=provider"
        ])));
        assert!(!is_cli_invocation(&args(&["--minimized"])));
    }

    #[test]
    fn parses_commands_and_options() {
        let inv = parse(&args(&["use", "My Relay", "--app", "codex"])).unwrap();
        assert_eq!(
            inv.command,
            Command::Run(Request::Use {
                app: "codex".into(),
                provider: "My Relay".into()
            })
        );
        let inv = parse(&args(&["--cli", "list", "--app=gemini", "--json"])).unwrap();
        assert!(inv.json);
        assert_eq!(
            inv.command,
            Command::Run(Request::List {
                app: Some("gemini".into())
            })
        );
        assert_eq!(
            parse(&args(&["use", "x"])).unwrap().command,
            Command::Run(Request::Use {
                app: "claude".into(),
                provider: "x".into()
            })
        );
        assert_eq!(
            parse(&args(&["proxy", "stop"])).unwrap().command,
            Command::Run(Request::ProxyStop)
        );
        assert_eq!(
            parse(&args(&["profile", "use", "work", "--app", "codex"]))
                .unwrap()
                .command,
            Command::Run(Request::ProfileUse {
                app: "codex".into(),
                name: "work".into()
            })
        );
        assert!(parse(&args(&["use"])).is_err());
        assert!(parse(&args(&["proxy", "restart"])).is_err());
        assert!(parse(&args(&["list", "--bogus"])).is_err());
        assert!(parse(&args(&["status", "extra"])).is_err());
        assert_eq!(
            parse(&args(&["--version"])).unwrap().command,
            Command::Version
        );
    }

    /// CCS-1023: the export path is made absolute on the CLI side.
    #[test]
    fn export_paths_resolve_against_the_shell_directory() {
        let cwd = std::path::Path::new(if cfg!(windows) {
            r"C:\work"
        } else {
            "/tmp/work"
        });
        let expected = cwd.join("x.sql").display().to_string();
        assert_eq!(resolve_against("x.sql", cwd), expected);
        let absolute = cwd.join("abs.sql").display().to_string();
        assert_eq!(resolve_against(&absolute, cwd), absolute);
        match parse(&args(&["export", "x.sql"])).unwrap().command {
            Command::Run(Request::Export { path }) => {
                assert!(std::path::Path::new(&path).is_absolute(), "{path}");
                assert!(path.ends_with("x.sql"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn completion_scripts_cover_every_shell_and_command() {
        for shell in ["bash", "zsh", "fish", "powershell"] {
            let script = completion_script(shell).unwrap();
            for cmd in SUBCOMMANDS {
                assert!(script.contains(cmd), "{shell} misses {cmd}");
            }
            assert!(script.contains("list --ids"), "{shell} completes providers");
        }
        assert!(completion_script("tcsh").is_err());
    }

    #[test]
    fn renders_human_output() {
        let list = serde_json::json!([
            {"app": "claude", "id": "a", "name": "Alpha", "current": true},
            {"app": "claude", "id": "b", "name": "Beta", "current": false}
        ]);
        let text = render(&Request::List { app: None }, &list, false);
        assert!(text.contains("* Alpha  (a)"));
        assert!(text.contains("  Beta  (b)"));
        assert_eq!(render(&Request::List { app: None }, &list, true), "a\nb");
    }
}
