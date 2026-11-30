//! FEAT-10: command-line entry points that run without opening the window.
//!
//! `cc-switch profile apply <name-or-id> [--scope <claude|claude-desktop|codex>]`
//! applies a project (all groups it captured, or only `--scope`) and exits,
//! so shell hooks (`direnv`, zsh `chpwd`) can switch projects per directory.
//! Any other arguments (deep links, `-psn_…` on macOS, nothing) start the app
//! normally.

use std::sync::Arc;

use crate::services::profile::{ProfilePayload, ProfileScope, ProfileService};

/// A parsed CLI request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CliCommand {
    ProfileApply { name: String, scope: Option<String> },
    Help,
}

pub(crate) const USAGE: &str =
    "Usage: cc-switch profile apply <name-or-id> [--scope <claude|claude-desktop|codex>]";

/// Parse the process arguments (without the program name). `Ok(None)` means
/// "not a CLI invocation, start the app".
pub(crate) fn parse_cli_args(args: &[String]) -> Result<Option<CliCommand>, String> {
    let Some(first) = args.first() else {
        return Ok(None);
    };
    if first != "profile" {
        return Ok(None);
    }
    match args.get(1).map(String::as_str) {
        Some("apply") => {}
        Some("help" | "--help" | "-h") | None => return Ok(Some(CliCommand::Help)),
        Some(other) => return Err(format!("unknown profile command '{other}'\n{USAGE}")),
    }
    let mut name = None;
    let mut scope = None;
    let mut rest = args[2..].iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--scope" => {
                let value = rest
                    .next()
                    .ok_or_else(|| format!("--scope needs a value\n{USAGE}"))?;
                scope = Some(value.clone());
            }
            "--help" | "-h" => return Ok(Some(CliCommand::Help)),
            value if value.starts_with("--scope=") => {
                scope = Some(value["--scope=".len()..].to_string());
            }
            value if value.starts_with("--") => {
                return Err(format!("unknown option '{value}'\n{USAGE}"));
            }
            value => {
                if name.is_some() {
                    return Err(format!("unexpected argument '{value}'\n{USAGE}"));
                }
                name = Some(value.to_string());
            }
        }
    }
    let name = name
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| format!("missing project name\n{USAGE}"))?;
    if let Some(scope) = &scope {
        ProfileScope::parse(scope).map_err(|e| format!("{e}\n{USAGE}"))?;
    }
    Ok(Some(CliCommand::ProfileApply { name, scope }))
}

/// Find a project by id, else by name (case-insensitive). Ambiguous names are
/// an error so a hook never applies the wrong project.
pub(crate) fn find_profile<'a>(
    profiles: &'a [crate::database::Profile],
    name_or_id: &str,
) -> Result<&'a crate::database::Profile, String> {
    if let Some(p) = profiles.iter().find(|p| p.id == name_or_id) {
        return Ok(p);
    }
    let wanted = name_or_id.trim().to_lowercase();
    let matches: Vec<_> = profiles
        .iter()
        .filter(|p| p.name.trim().to_lowercase() == wanted)
        .collect();
    match matches.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("no project named '{name_or_id}'")),
        _ => Err(format!(
            "{} projects are named '{name_or_id}'; use the project id",
            matches.len()
        )),
    }
}

/// The groups to apply: `--scope`, else every group the project captured.
pub(crate) fn scopes_to_apply(
    payload: &ProfilePayload,
    scope: Option<&str>,
) -> Result<Vec<ProfileScope>, String> {
    if let Some(scope) = scope {
        return Ok(vec![ProfileScope::parse(scope).map_err(|e| e.to_string())?]);
    }
    let captured: Vec<_> = ProfileScope::ALL
        .into_iter()
        .filter(|s| payload.scope_captured(*s))
        .collect();
    if captured.is_empty() {
        Err("the project has no captured configuration yet; pass --scope".to_string())
    } else {
        Ok(captured)
    }
}

/// Run a CLI request if the process was started with one. Returns the exit
/// code; `None` means start the app as usual.
pub(crate) fn run_if_requested() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(None) => None,
        Ok(Some(CliCommand::Help)) => {
            println!("{USAGE}");
            Some(0)
        }
        Ok(Some(CliCommand::ProfileApply { name, scope })) => {
            Some(match apply_profile(&name, scope.as_deref()) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("cc-switch: {e}");
                    1
                }
            })
        }
        Err(e) => {
            eprintln!("cc-switch: {e}");
            Some(2)
        }
    }
}

fn apply_profile(name: &str, scope: Option<&str>) -> Result<(), String> {
    // Honour a custom config dir chosen in the app (normally read through the
    // Tauri store once the app is running).
    crate::app_store::load_override_from_default_store_file();
    let db = crate::database::Database::init().map_err(|e| e.to_string())?;
    let state = crate::store::AppState::new(Arc::new(db));

    let outcome = tauri::async_runtime::block_on(apply_profile_with_state(&state, name, scope))?;
    for warning in &outcome.warnings {
        eprintln!("cc-switch: warning: {warning}");
    }
    for scope in &outcome.scopes {
        println!(
            "Applied project '{}' ({})",
            outcome.profile_name,
            scope.as_str()
        );
    }
    notify_running_app(&outcome);
    Ok(())
}

/// What a CLI apply did.
#[derive(Debug)]
pub(crate) struct CliApplyOutcome {
    pub profile_id: String,
    pub profile_name: String,
    pub scopes: Vec<ProfileScope>,
    pub warnings: Vec<String>,
    /// The last apply left no takeover active (see [`ProfileService::apply`]).
    pub should_stop_proxy: bool,
}

/// Apply `name` (all captured groups, or `scope`) and honour
/// `should_stop_proxy` like the GUI apply does.
pub(crate) async fn apply_profile_with_state(
    state: &crate::store::AppState,
    name: &str,
    scope: Option<&str>,
) -> Result<CliApplyOutcome, String> {
    let profiles = state.db.get_all_profiles().map_err(|e| e.to_string())?;
    let profile = find_profile(&profiles, name)?.clone();
    let payload: ProfilePayload =
        serde_json::from_str(&profile.payload).map_err(|e| format!("invalid project data: {e}"))?;
    let scopes = scopes_to_apply(&payload, scope)?;

    let mut warnings = Vec::new();
    let mut should_stop_proxy = false;
    for scope in &scopes {
        let (scope_warnings, stop) = ProfileService::apply(state, &profile.id, *scope)
            .await
            .map_err(|e| e.to_string())?;
        warnings.extend(scope_warnings);
        // Each apply re-evaluates "any takeover left?"; the last one is final.
        should_stop_proxy = stop;
    }
    if should_stop_proxy {
        stop_proxy_after_cli_apply(state).await;
    }
    Ok(CliApplyOutcome {
        profile_id: profile.id,
        profile_name: profile.name,
        scopes,
        warnings,
        should_stop_proxy,
    })
}

/// The GUI apply calls `ProxyService::stop()`, which stops the server and
/// turns the global proxy switch off. The proxy server never runs in this
/// short-lived process, so turn the persisted switch off here; a running app
/// stops its own server when it receives the signal ([`notify_running_app`]).
async fn stop_proxy_after_cli_apply(state: &crate::store::AppState) {
    if state.proxy_service.is_running().await {
        if let Err(e) = state.proxy_service.stop().await {
            log::warn!("[Profile] 停止代理失败: {e}");
        }
        return;
    }
    match state.db.get_global_proxy_config().await {
        Ok(mut config) if config.proxy_enabled => {
            config.proxy_enabled = false;
            if let Err(e) = state.db.update_global_proxy_config(config).await {
                eprintln!("cc-switch: warning: could not turn the proxy switch off: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => eprintln!("cc-switch: warning: could not read the proxy settings: {e}"),
    }
}

/// Tell a running app instance to reload and refresh its UI / tray (and stop
/// its proxy when `should_stop_proxy`).
fn notify_running_app(outcome: &CliApplyOutcome) {
    let signal = crate::services::profile_signal::ProfileAppliedSignal::new(
        &outcome.profile_id,
        outcome
            .scopes
            .iter()
            .map(|s| s.as_str().to_string())
            .collect(),
        outcome.should_stop_proxy,
    );
    if let Err(e) = crate::services::profile_signal::publish(&signal) {
        eprintln!("cc-switch: warning: could not notify a running CC Switch: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn non_cli_arguments_start_the_app() {
        assert_eq!(parse_cli_args(&args(&[])), Ok(None));
        assert_eq!(
            parse_cli_args(&args(&["ccswitch://v1/import?x=1"])),
            Ok(None)
        );
        assert_eq!(parse_cli_args(&args(&["-psn_0_12345"])), Ok(None));
    }

    #[test]
    fn parses_profile_apply() {
        assert_eq!(
            parse_cli_args(&args(&["profile", "apply", "Work"])),
            Ok(Some(CliCommand::ProfileApply {
                name: "Work".into(),
                scope: None
            }))
        );
        assert_eq!(
            parse_cli_args(&args(&["profile", "apply", "--scope", "codex", "Client A"])),
            Ok(Some(CliCommand::ProfileApply {
                name: "Client A".into(),
                scope: Some("codex".into())
            }))
        );
        assert_eq!(
            parse_cli_args(&args(&["profile", "apply", "Work", "--scope=claude"])),
            Ok(Some(CliCommand::ProfileApply {
                name: "Work".into(),
                scope: Some("claude".into())
            }))
        );
    }

    #[test]
    fn help_and_usage_errors() {
        assert_eq!(
            parse_cli_args(&args(&["profile"])),
            Ok(Some(CliCommand::Help))
        );
        assert_eq!(
            parse_cli_args(&args(&["profile", "apply", "-h"])),
            Ok(Some(CliCommand::Help))
        );
        assert!(parse_cli_args(&args(&["profile", "apply"])).is_err());
        assert!(parse_cli_args(&args(&["profile", "remove", "x"])).is_err());
        assert!(parse_cli_args(&args(&["profile", "apply", "a", "b"])).is_err());
        assert!(parse_cli_args(&args(&["profile", "apply", "a", "--scope"])).is_err());
        assert!(parse_cli_args(&args(&["profile", "apply", "a", "--scope", "nope"])).is_err());
        assert!(parse_cli_args(&args(&["profile", "apply", "a", "--force"])).is_err());
    }

    fn profile(id: &str, name: &str) -> crate::database::Profile {
        crate::database::Profile {
            id: id.into(),
            name: name.into(),
            payload: "{}".into(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn finds_profiles_by_id_then_unique_name() {
        let profiles = vec![
            profile("id-1", "Work"),
            profile("id-2", "Home"),
            profile("id-3", "home"),
        ];
        assert_eq!(find_profile(&profiles, "id-2").unwrap().id, "id-2");
        assert_eq!(find_profile(&profiles, "work").unwrap().id, "id-1");
        assert!(find_profile(&profiles, "Home")
            .unwrap_err()
            .contains("2 projects"));
        assert!(find_profile(&profiles, "missing").is_err());
    }

    #[test]
    fn scopes_default_to_captured_groups() {
        let payload = ProfilePayload::default();
        assert!(scopes_to_apply(&payload, None).is_err());
        assert_eq!(
            scopes_to_apply(&payload, Some("codex")).unwrap(),
            vec![ProfileScope::Codex]
        );
    }

    /// FEAT-10: the CLI applies a project to the database and live config
    /// without any Tauri window.
    #[test]
    #[serial_test::serial]
    fn cli_apply_switches_the_current_project() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let state =
            crate::store::AppState::new(Arc::new(crate::database::Database::init().unwrap()));
        let created = ProfileService::create(&state, "Work", ProfileScope::Claude).unwrap();
        drop(state);

        let result = apply_profile("work", Some("claude"));
        let db = crate::database::Database::init().unwrap();
        let current = db
            .get_current_profile_id(ProfileScope::Claude.as_str())
            .unwrap();

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        result.unwrap();
        assert_eq!(current.as_deref(), Some(created.id.as_str()));
    }

    /// FEAT-10 (c): the CLI honours `should_stop_proxy` like the GUI apply
    /// (the global proxy switch goes off) and (b) notifies a running app.
    #[tokio::test]
    #[serial_test::serial]
    async fn cli_apply_turns_proxy_off_and_signals_running_app() {
        use crate::services::profile::test_fixtures::{
            current_claude, state_with_project, TestHome,
        };
        let home = TestHome::new();
        let (state, project_id) = state_with_project(&home).await;
        let mut global = state.db.get_global_proxy_config().await.unwrap();
        global.proxy_enabled = true;
        state.db.update_global_proxy_config(global).await.unwrap();
        let mut watcher = crate::services::profile_signal::SignalWatcher::new();

        let outcome = apply_profile_with_state(&state, "project a", None)
            .await
            .expect("apply");
        assert_eq!(outcome.profile_id, project_id);
        assert_eq!(outcome.scopes, vec![ProfileScope::Claude]);
        assert!(outcome.should_stop_proxy);
        assert_eq!(current_claude(&state).as_deref(), Some("p1"));
        assert!(
            !state
                .db
                .get_global_proxy_config()
                .await
                .unwrap()
                .proxy_enabled,
            "proxy switch turned off like ProxyService::stop"
        );

        notify_running_app(&outcome);
        let signal = watcher.poll().expect("running app is notified");
        assert_eq!(signal.profile_id, project_id);
        assert_eq!(signal.scopes, vec!["claude".to_string()]);
        assert!(signal.stop_proxy);
    }
}
