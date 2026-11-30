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
//! ```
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
}
