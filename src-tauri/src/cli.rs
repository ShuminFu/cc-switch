//! `cc-switch-cli`：无界面的命令行入口（FEAT-13，第一阶段）
//!
//! 与桌面端共享同一个数据库（WAL，REF-04）与服务层，可在 SSH / 开发机上使用：
//!
//! ```text
//! cc-switch-cli list [<app>] [--json]
//! cc-switch-cli current <app> [--json]
//! cc-switch-cli switch <app> <provider-id-or-name>
//! cc-switch-cli profiles [--json]
//! cc-switch-cli profile apply <profile-id-or-name> <scope>
//! cc-switch-cli usage [--days N] [--app <app>] [--json]
//! cc-switch-cli proxy status [--json]
//! cc-switch-cli proxy serve
//! ```
//!
//! `proxy serve` 是无界面代理守护进程：在前台运行本地代理直到 Ctrl-C，
//! 不改写任何应用的 live 配置（接管仍在桌面端开启）。
//!
//! 代理接管期间切换供应商需要正在运行的本地路由，CLI 会拒绝并提示在桌面端操作。

use std::str::FromStr;
use std::sync::Arc;

use serde_json::json;

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::ProviderService;
use crate::store::AppState;

const USAGE: &str = "\
cc-switch-cli — manage CC Switch providers from the terminal

USAGE:
    cc-switch-cli list [<app>] [--json]
    cc-switch-cli current <app> [--json]
    cc-switch-cli switch <app> <provider-id-or-name>
    cc-switch-cli profiles [--json]
    cc-switch-cli profile apply <profile-id-or-name> <scope>
    cc-switch-cli usage [--days N] [--app <app>] [--json]
    cc-switch-cli proxy status [--json]
    cc-switch-cli proxy serve        (run the local proxy headless until Ctrl-C)

PROFILE SCOPES:
    claude, claude-desktop, codex, gemini, grokbuild

APPS:
    claude, claude-desktop, codex, gemini, grokbuild, opencode, openclaw, hermes
";

/// 解析后的命令
#[derive(Debug, PartialEq, Eq)]
enum Command {
    List { app: Option<String> },
    Current { app: String },
    Switch { app: String, provider: String },
    Profiles,
    ProfileApply { profile: String, scope: String },
    Usage { days: i64, app: Option<String> },
    ProxyStatus,
    ProxyServe,
    Help,
}

#[derive(Debug)]
struct Parsed {
    command: Command,
    json: bool,
}

fn parse_args(args: &[String]) -> Result<Parsed, String> {
    let mut json = false;
    let mut days: i64 = 7;
    let mut app_flag: Option<String> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--json" => json = true,
            "-h" | "--help" => {
                return Ok(Parsed {
                    command: Command::Help,
                    json,
                })
            }
            "--days" => {
                let value = iter.next().ok_or("--days needs a value")?;
                days = value
                    .parse::<i64>()
                    .ok()
                    .filter(|d| *d > 0 && *d <= 3650)
                    .ok_or_else(|| format!("invalid --days value: {value}"))?;
            }
            "--app" => {
                app_flag = Some(iter.next().ok_or("--app needs a value")?.clone());
            }
            other if other.starts_with("--") => return Err(format!("unknown option: {other}")),
            other => positional.push(other.to_string()),
        }
    }

    let mut rest = positional.into_iter();
    let command = match rest.next().as_deref() {
        None | Some("help") => Command::Help,
        Some("list") => Command::List { app: rest.next() },
        Some("current") => Command::Current {
            app: rest.next().ok_or("usage: current <app>")?,
        },
        Some("switch") => {
            let app = rest.next().ok_or("usage: switch <app> <provider>")?;
            let provider = rest.next().ok_or("usage: switch <app> <provider>")?;
            Command::Switch { app, provider }
        }
        Some("profiles") => Command::Profiles,
        Some("profile") => match rest.next().as_deref() {
            Some("apply") => {
                let profile = rest
                    .next()
                    .ok_or("usage: profile apply <profile> <scope>")?;
                let scope = rest
                    .next()
                    .ok_or("usage: profile apply <profile> <scope>")?;
                Command::ProfileApply { profile, scope }
            }
            _ => return Err("usage: profile apply <profile> <scope>".to_string()),
        },
        Some("proxy") => match rest.next().as_deref() {
            Some("status") => Command::ProxyStatus,
            Some("serve") => Command::ProxyServe,
            _ => return Err("usage: proxy status | proxy serve".to_string()),
        },
        Some("usage") => Command::Usage {
            days,
            app: app_flag,
        },
        Some(other) => return Err(format!("unknown command: {other}")),
    };
    Ok(Parsed { command, json })
}

fn parse_app(value: &str) -> Result<AppType, AppError> {
    AppType::from_str(value).map_err(|_| AppError::InvalidInput(format!("unknown app: {value}")))
}

/// 入口：返回进程退出码
pub fn run(args: Vec<String>) -> i32 {
    let parsed = match parse_args(&args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return 2;
        }
    };
    if parsed.command == Command::Help {
        print!("{USAGE}");
        return 0;
    }
    // CLI 的入口：在此唯一一处同步驱动异步服务层（REF-17）
    #[allow(clippy::disallowed_methods)]
    let outcome = tauri::async_runtime::block_on(execute(parsed));
    match outcome {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

fn open_state() -> Result<AppState, AppError> {
    let db = Arc::new(Database::init()?);
    Ok(AppState::new(db))
}

async fn execute(parsed: Parsed) -> Result<(), AppError> {
    let state = open_state()?;
    let json_out = parsed.json;
    match parsed.command {
        Command::Help => Ok(()),
        Command::ProxyStatus => proxy_status(&state.db, json_out),
        Command::ProxyServe => proxy_serve(state.db.clone()).await,
        Command::List { app } => {
            let apps: Vec<AppType> = match app {
                Some(a) => vec![parse_app(&a)?],
                None => AppType::all().collect(),
            };
            let mut out = Vec::new();
            for app in apps {
                let current = crate::settings::get_effective_current_provider(&state.db, &app)?;
                for (id, provider) in state.db.get_all_providers(app.as_str())? {
                    out.push(json!({
                        "app": app.as_str(),
                        "id": id,
                        "name": provider.name,
                        "current": current.as_deref() == Some(id.as_str()),
                    }));
                }
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            } else {
                for row in out {
                    println!(
                        "{} {:<15} {:<36} {}",
                        if row["current"].as_bool() == Some(true) {
                            "*"
                        } else {
                            " "
                        },
                        row["app"].as_str().unwrap_or_default(),
                        row["id"].as_str().unwrap_or_default(),
                        row["name"].as_str().unwrap_or_default()
                    );
                }
            }
            Ok(())
        }
        Command::Current { app } => {
            let app = parse_app(&app)?;
            let current = crate::settings::get_effective_current_provider(&state.db, &app)?;
            let name = match &current {
                Some(id) => state
                    .db
                    .get_provider_by_id(id, app.as_str())?
                    .map(|p| p.name),
                None => None,
            };
            if json_out {
                println!(
                    "{}",
                    json!({ "app": app.as_str(), "id": current, "name": name })
                );
            } else {
                match (current, name) {
                    (Some(id), Some(name)) => println!("{name} ({id})"),
                    (Some(id), None) => println!("{id}"),
                    _ => println!("(none)"),
                }
            }
            Ok(())
        }
        Command::Switch { app, provider } => {
            let app = parse_app(&app)?;
            // 接管中的应用 live 配置属于本地路由，切换需由正在运行的桌面端完成
            if state.db.has_live_backup_sync(app.as_str()) {
                return Err(AppError::Message(format!(
                    "{} is taken over by local routing; switch providers in the CC Switch app instead",
                    app.as_str()
                )));
            }
            let providers = state.db.get_all_providers(app.as_str())?;
            let id = if providers.contains_key(&provider) {
                provider.clone()
            } else {
                let matches: Vec<&String> = providers
                    .iter()
                    .filter(|(_, p)| p.name.eq_ignore_ascii_case(&provider))
                    .map(|(id, _)| id)
                    .collect();
                match matches.as_slice() {
                    [id] => (*id).clone(),
                    [] => {
                        return Err(AppError::InvalidInput(format!(
                            "no {} provider with id or name '{provider}'",
                            app.as_str()
                        )))
                    }
                    _ => {
                        return Err(AppError::InvalidInput(format!(
                            "'{provider}' matches several providers; use the id"
                        )))
                    }
                }
            };
            let result = ProviderService::switch(&state, app.clone(), &id).await?;
            for warning in &result.warnings {
                eprintln!("warning: {warning}");
            }
            if json_out {
                println!(
                    "{}",
                    json!({ "app": app.as_str(), "id": id, "warnings": result.warnings })
                );
            } else {
                println!("switched {} to {id}", app.as_str());
            }
            Ok(())
        }
        Command::Profiles => {
            let profiles = state.db.get_all_profiles()?;
            if json_out {
                let rows: Vec<_> = profiles
                    .iter()
                    .map(|p| json!({ "id": p.id, "name": p.name }))
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows).unwrap_or_default()
                );
            } else {
                for p in profiles {
                    println!("{:<36} {}", p.id, p.name);
                }
            }
            Ok(())
        }
        Command::ProfileApply { profile, scope } => {
            let scope = crate::services::profile::ProfileScope::parse(&scope)?;
            // 与 switch 一致：接管中的应用由桌面端的本地路由管理，CLI 不动它
            if let Some(app) = scope
                .apps()
                .iter()
                .find(|app| state.db.has_live_backup_sync(app.as_str()))
            {
                return Err(AppError::Message(format!(
                    "{} is taken over by local routing; apply the profile in the CC Switch app instead",
                    app.as_str()
                )));
            }
            let profiles = state.db.get_all_profiles()?;
            let target = profiles
                .iter()
                .find(|p| p.id == profile)
                .or_else(|| {
                    let mut by_name = profiles
                        .iter()
                        .filter(|p| p.name.eq_ignore_ascii_case(&profile));
                    match (by_name.next(), by_name.next()) {
                        (Some(one), None) => Some(one),
                        _ => None,
                    }
                })
                .ok_or_else(|| {
                    AppError::InvalidInput(format!("no single profile matches '{profile}'"))
                })?;
            let (warnings, _stop_proxy) =
                crate::services::profile::ProfileService::apply(&state, &target.id, scope).await?;
            for warning in &warnings {
                eprintln!("warning: {warning}");
            }
            if json_out {
                println!(
                    "{}",
                    json!({ "profile": target.id, "scope": scope.as_str(), "warnings": warnings })
                );
            } else {
                println!("applied '{}' to {}", target.name, scope.as_str());
            }
            Ok(())
        }
        Command::Usage { days, app } => {
            if let Some(a) = &app {
                parse_app(a)?;
            }
            let start = chrono::Utc::now().timestamp() - days * 86_400;
            let summary =
                state
                    .db
                    .get_usage_summary(Some(start), None, app.as_deref(), None, None)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&summary).unwrap_or_default()
                );
            } else {
                println!(
                    "last {days} day(s){}",
                    app.map(|a| format!(" · {a}")).unwrap_or_default()
                );
                println!("  requests      {}", summary.total_requests);
                println!(
                    "  cost (USD)    {}{}",
                    if summary.unpriced_request_count > 0 {
                        "≥ "
                    } else {
                        ""
                    },
                    summary.total_cost
                );
                println!("  input tokens  {}", summary.total_input_tokens);
                println!("  output tokens {}", summary.total_output_tokens);
                println!("  cache hit     {:.1}%", summary.cache_hit_rate * 100.0);
            }
            Ok(())
        }
    }
}

/// 本地代理是否在监听：对 `/health` 发起一次带超时的 HTTP 请求
fn probe_proxy_health(address: &str, port: u16) -> bool {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;

    let host = match address {
        "0.0.0.0" | "" => "127.0.0.1",
        "::" => "::1",
        other => other,
    };
    let Some(target) = (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
    else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&target, Duration::from_millis(800)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 64];
    matches!(stream.read(&mut buf), Ok(n) if n > 0 && buf[..n].starts_with(b"HTTP/1.1 200"))
}

/// `proxy status`：监听地址、是否在运行、各应用的接管开关
fn proxy_status(db: &Database, json_out: bool) -> Result<(), AppError> {
    let config = db.get_proxy_config()?;
    let running = probe_proxy_health(&config.listen_address, config.listen_port);
    let mut takeover = serde_json::Map::new();
    for app in AppType::all().filter(|app| app.capabilities().proxy_takeover) {
        let enabled = db
            .get_proxy_config_for_app(app.as_str())
            .map(|c| c.enabled)
            .unwrap_or(false);
        takeover.insert(app.as_str().to_string(), json!(enabled));
    }
    if json_out {
        println!(
            "{}",
            json!({
                "address": config.listen_address,
                "port": config.listen_port,
                "running": running,
                "takeover": takeover,
            })
        );
        return Ok(());
    }
    println!(
        "proxy {}:{} — {}",
        config.listen_address,
        config.listen_port,
        if running { "running" } else { "not running" }
    );
    for (app, enabled) in &takeover {
        println!(
            "  {app:<12} takeover {}",
            if enabled.as_bool() == Some(true) {
                "on"
            } else {
                "off"
            }
        );
    }
    Ok(())
}

/// `proxy serve`：无界面运行本地代理，直到 Ctrl-C
async fn proxy_serve(db: Arc<Database>) -> Result<(), AppError> {
    let config = db.get_proxy_config()?;
    if probe_proxy_health(&config.listen_address, config.listen_port) {
        return Err(AppError::InvalidInput(format!(
            "a proxy is already listening on {}:{} (is the desktop app running?)",
            config.listen_address, config.listen_port
        )));
    }
    let server = crate::proxy::server::ProxyServer::new(config, db, None);
    let info = server
        .start()
        .await
        .map_err(|e| AppError::Message(format!("failed to start proxy: {e}")))?;
    println!(
        "cc-switch proxy listening on {}:{} — press Ctrl-C to stop",
        info.address, info.port
    );
    let _ = tokio::signal::ctrl_c().await;
    server
        .stop()
        .await
        .map_err(|e| AppError::Message(format!("failed to stop proxy: {e}")))?;
    println!("proxy stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("cc-switch-cli")
            .chain(list.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn parses_commands_and_flags() {
        let p = parse_args(&args(&["list", "codex", "--json"])).unwrap();
        assert_eq!(
            p.command,
            Command::List {
                app: Some("codex".into())
            }
        );
        assert!(p.json);

        let p = parse_args(&args(&["switch", "claude", "My Provider"])).unwrap();
        assert_eq!(
            p.command,
            Command::Switch {
                app: "claude".into(),
                provider: "My Provider".into()
            }
        );

        let p = parse_args(&args(&["usage", "--days", "30", "--app", "gemini"])).unwrap();
        assert_eq!(
            p.command,
            Command::Usage {
                days: 30,
                app: Some("gemini".into())
            }
        );

        assert_eq!(parse_args(&args(&[])).unwrap().command, Command::Help);

        let p = parse_args(&args(&["profile", "apply", "Work", "codex"])).unwrap();
        assert_eq!(
            p.command,
            Command::ProfileApply {
                profile: "Work".into(),
                scope: "codex".into()
            }
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse_args(&args(&["switch", "claude"])).is_err());
        assert!(parse_args(&args(&["usage", "--days", "0"])).is_err());
        assert!(parse_args(&args(&["frobnicate"])).is_err());
        assert!(parse_args(&args(&["list", "--nope"])).is_err());
    }

    #[test]
    fn parses_proxy_commands() {
        let p = parse_args(&args(&["proxy", "status", "--json"])).unwrap();
        assert_eq!(p.command, Command::ProxyStatus);
        assert!(p.json);
        assert_eq!(
            parse_args(&args(&["proxy", "serve"])).unwrap().command,
            Command::ProxyServe
        );
        assert!(parse_args(&args(&["proxy"])).is_err());
        assert!(parse_args(&args(&["proxy", "restart"])).is_err());
    }

    /// FEAT-13：健康探测能区分"有代理在监听"与"端口空闲"
    #[tokio::test]
    async fn health_probe_detects_a_running_proxy() {
        let db = Arc::new(Database::memory().unwrap());
        let server = crate::proxy::server::ProxyServer::new(
            crate::proxy::types::ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db,
            None,
        );
        let info = server.start().await.expect("proxy starts");
        let port = info.port;
        let running = tokio::task::spawn_blocking(move || probe_proxy_health("127.0.0.1", port))
            .await
            .unwrap();
        assert!(running, "running proxy answers /health");
        server.stop().await.unwrap();

        // 停止后同一端口不再应答
        let stopped = tokio::task::spawn_blocking(move || probe_proxy_health("127.0.0.1", port))
            .await
            .unwrap();
        assert!(!stopped, "stopped proxy is reported as not running");
        // 0.0.0.0 映射到回环地址
        assert!(!probe_proxy_health("0.0.0.0", port));
    }
}
