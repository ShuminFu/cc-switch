use super::*;

#[test]
fn json_and_toml_checks() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("a.json");
    std::fs::write(&good, "{\"a\":1}").unwrap();
    let bad = dir.path().join("b.json");
    std::fs::write(&bad, "{nope").unwrap();
    assert_eq!(check_json_file("x", &good).status, CheckStatus::Ok);
    assert_eq!(check_json_file("x", &bad).status, CheckStatus::Error);
    assert_eq!(
        check_json_file("x", &dir.path().join("missing.json")).status,
        CheckStatus::Skipped
    );
    let toml = dir.path().join("c.toml");
    std::fs::write(&toml, "model = \"x\"\n").unwrap();
    assert_eq!(check_toml_file("x", &toml).status, CheckStatus::Ok);
    std::fs::write(&toml, "model = ").unwrap();
    assert_eq!(check_toml_file("x", &toml).status, CheckStatus::Error);
}

#[cfg(unix)]
#[test]
fn permission_check_flags_world_readable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("auth.json");
    std::fs::write(&f, "{}").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    let c = check_private_permissions("p", &f);
    assert_eq!(c.status, CheckStatus::Warn);
    assert_eq!(c.fix.as_deref(), Some("fixPermissions"));
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(check_private_permissions("p", &f).status, CheckStatus::Ok);
}

/// SEC-12: the doctor lists CC Switch's own data and fixes files and dirs.
#[test]
fn sec12_secret_files_cover_db_vault_logs_and_crash_log() {
    let ids: Vec<&str> = secret_files().iter().map(|(id, _)| *id).collect();
    for id in [
        "permissions.appConfigDir",
        "permissions.database",
        "permissions.databaseWal",
        "permissions.databaseShm",
        "permissions.secretVault",
        "permissions.backups",
        "permissions.logs",
        "permissions.crashLog",
    ] {
        assert!(ids.contains(&id), "{id} missing");
    }
}

#[cfg(unix)]
#[test]
fn sec12_fix_permissions_tightens_files_and_directories() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let db = data.join("cc-switch.db");
    let log = data.join("crash.log");
    std::fs::write(&db, b"x").unwrap();
    std::fs::write(&log, b"x").unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o644)).unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o666)).unwrap();
    let items = vec![
        ("permissions.appConfigDir", data.clone()),
        ("permissions.database", db.clone()),
        ("permissions.crashLog", log.clone()),
        ("permissions.secretVault", data.join("missing.vault")),
    ];
    for (id, path) in &items[..3] {
        assert_eq!(
            check_private_permissions(id, path).status,
            CheckStatus::Warn
        );
    }
    assert_eq!(
        check_private_permissions("permissions.secretVault", &items[3].1).status,
        CheckStatus::Skipped
    );

    assert_eq!(fix_permissions_of(&items).unwrap(), 3);
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&data), 0o700);
    assert_eq!(mode(&db), 0o600);
    assert_eq!(mode(&log), 0o600);
    for (id, path) in &items[..3] {
        assert_eq!(check_private_permissions(id, path).status, CheckStatus::Ok);
    }
    assert_eq!(fix_permissions_of(&items).unwrap(), 0, "idempotent");
}

#[test]
fn sec12_broad_windows_acl_entries_are_reported() {
    let out = "C:\\Users\\a\\.cc-switch\\cc-switch.db BUILTIN\\Users:(I)(RX)\n                                 NT AUTHORITY\\SYSTEM:(I)(F)\n                                 HOST\\a:(I)(F)\n                                 Everyone:(R)\n";
    let broad = broad_acl_entries(out);
    assert_eq!(broad, vec!["BUILTIN\\Users:(I)(RX)", "Everyone:(R)"]);
    assert!(broad_acl_entries("C:\\x HOST\\a:(F)\n NT AUTHORITY\\SYSTEM:(F)").is_empty());
}

#[test]
fn report_text_is_redacted() {
    let report = HealthReport {
        app_version: "1".into(),
        os: "linux".into(),
        generated_at: "now".into(),
        checks: vec![HealthCheck::new(
            "env.claude",
            CheckStatus::Warn,
            "overridden by ANTHROPIC_API_KEY=sk-ant-api03-SECRETSECRET",
        )],
    };
    let text = report.to_text();
    assert!(!text.contains("SECRETSECRET"));
    assert!(text.contains("[WARN] env.claude"));
}

#[test]
fn takeover_check_flags_placeholder_without_proxy() {
    let c = takeover_check(&AppType::Claude, true, false);
    assert_eq!(c.id, "takeover.claude");
    assert_eq!(c.status, CheckStatus::Error);
    assert_eq!(c.fix.as_deref(), Some("startProxy"));
    assert_eq!(
        takeover_check(&AppType::Codex, true, true).status,
        CheckStatus::Ok
    );
    let c = takeover_check(&AppType::Gemini, false, false);
    assert_eq!(c.status, CheckStatus::Ok);
    assert!(c.fix.is_none());
}

#[test]
fn proxy_running_check_reports_state() {
    assert_eq!(proxy_running_check(true).status, CheckStatus::Ok);
    assert_eq!(proxy_running_check(false).status, CheckStatus::Skipped);
}

#[test]
fn env_conflict_check_lists_overrides_redacted() {
    use crate::services::env_checker::EnvConflict;
    assert_eq!(
        env_conflict_check("claude", Ok(vec![])).status,
        CheckStatus::Ok
    );
    let c = env_conflict_check(
        "claude",
        Ok(vec![EnvConflict {
            var_name: "ANTHROPIC_API_KEY".into(),
            var_value: "sk-ant-api03-SECRETSECRETSECRET".into(),
            source_type: "file".into(),
            source_path: "/home/u/.zshrc:3".into(),
        }]),
    );
    assert_eq!(c.id, "env.claude");
    assert_eq!(c.status, CheckStatus::Warn);
    assert!(c.detail.contains("ANTHROPIC_API_KEY"));
    assert!(!c.detail.contains("SECRETSECRET"));
    assert_eq!(
        env_conflict_check(
            "codex",
            Err(crate::domain_err!(
                crate::services::error::EnvErrorKind::File,
                "env.invalidFilePath"
            ))
        )
        .status,
        CheckStatus::Warn
    );
}

#[test]
fn integrity_check_runs_full_pragma() {
    let db = crate::database::Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    let result = database_integrity(&conn);
    assert_eq!(result.as_deref(), Ok("ok"));
    assert_eq!(integrity_check_result(result).status, CheckStatus::Ok);
    let src = include_str!("../health_check.rs");
    let pragma = ["PRAGMA", "quick_check"].join(" ");
    assert!(
        !src.contains(&pragma),
        "use integrity_check, not quick_check"
    );
}

#[test]
fn integrity_check_detects_index_corruption() {
    // Point an index at a different column behind SQLite's back: the
    // index entries no longer match the rows, which integrity_check
    // reports (quick_check does not verify index contents).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corrupt.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (a INTEGER, b INTEGER); CREATE INDEX t_a ON t(a);
                 INSERT INTO t VALUES (1, 30), (2, 20), (3, 10);
                 PRAGMA writable_schema = ON;
                 UPDATE sqlite_master SET sql = 'CREATE INDEX t_a ON t(b)' WHERE name = 't_a';
                 PRAGMA writable_schema = OFF;",
        )
        .unwrap();
    }
    let conn = rusqlite::Connection::open(&path).unwrap();
    let result = database_integrity(&conn).unwrap();
    assert_ne!(result, "ok");
    let c = integrity_check_result(Ok(result));
    assert_eq!(c.status, CheckStatus::Error);
    assert_eq!(
        integrity_check_result(Err("disk I/O error".into())).status,
        CheckStatus::Error
    );
}

#[test]
fn proxy_port_check_free_in_use_and_reachable() {
    // Port held by someone else while the proxy is stopped: warn.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let busy = check_proxy_port(false, "127.0.0.1", port);
    assert_eq!(busy.id, "proxy.port");
    assert_eq!(busy.status, CheckStatus::Warn, "{}", busy.detail);

    // Proxy running and listening there: reachable.
    let ok = check_proxy_port(true, "127.0.0.1", port);
    assert_eq!(ok.status, CheckStatus::Ok, "{}", ok.detail);
    let any = check_proxy_port(true, "0.0.0.0", port);
    assert_eq!(any.status, CheckStatus::Ok, "{}", any.detail);

    drop(listener);

    // Nobody listening: free when stopped, error when "running". Use a
    // port that never accepted a connection: the one above can sit in
    // TIME_WAIT after the reachability probes, and then bind() fails.
    // Parallel tests open many listeners, so a port released here can be
    // taken again before the check runs: retry with fresh ports until one
    // is still free, then check both directions on it.
    let mut verified = false;
    for _ in 0..20 {
        let free_port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        if check_proxy_port(false, "127.0.0.1", free_port).status != CheckStatus::Ok {
            continue; // someone grabbed it meanwhile
        }
        if check_proxy_port(true, "127.0.0.1", free_port).status == CheckStatus::Error {
            verified = true;
            break;
        }
    }
    assert!(verified, "no free port behaved as free and unreachable");
    assert_eq!(
        check_proxy_port(false, "127.0.0.1", 0).status,
        CheckStatus::Ok
    );
}

#[test]
fn cli_version_check_outcomes() {
    assert_eq!(
        parse_version_output("Claude Code\n2.1.7 (Claude Code)\n").as_deref(),
        Some("2.1.7 (Claude Code)")
    );
    assert_eq!(parse_version_output("no digits here"), None);

    let ok = cli_version_check(
        "cli.codex",
        CliProbe::Output {
            success: true,
            stdout: "codex-cli 0.98.0\n".into(),
        },
    );
    assert_eq!(ok.status, CheckStatus::Ok);
    assert_eq!(ok.detail, "codex-cli 0.98.0");
    assert_eq!(
        cli_version_check("cli.claude", CliProbe::NotInstalled).status,
        CheckStatus::Skipped
    );
    assert_eq!(
        cli_version_check(
            "cli.gemini",
            CliProbe::Output {
                success: false,
                stdout: String::new()
            }
        )
        .status,
        CheckStatus::Warn
    );
    assert_eq!(
        cli_version_check("cli.gemini", CliProbe::Failed("timeout".into())).status,
        CheckStatus::Warn
    );
}

#[cfg(unix)]
#[test]
fn probe_cli_runs_real_programs() {
    assert!(matches!(
        probe_cli(
            "cc-switch-definitely-missing-tool",
            std::time::Duration::from_secs(2)
        ),
        CliProbe::NotInstalled
    ));
    // `sh --version` may fail on dash; any non-NotInstalled answer proves
    // the probe ran the binary.
    assert!(!matches!(
        probe_cli("sh", std::time::Duration::from_secs(5)),
        CliProbe::NotInstalled
    ));
}

/// PERF-09: a `--version` that prints far more than a pipe buffer must
/// not deadlock the probe (it used to read stdout only after exit).
#[cfg(unix)]
#[test]
fn probe_cli_survives_huge_version_output() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("chatty-tool");
    std::fs::write(
        &script,
        "#!/bin/sh\nhead -c 2000000 /dev/zero | tr '\\0' 'v'\necho\necho 1.2.3\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A deadlocked probe would be killed at the timeout and not report a
    // successful exit with the trailing output, so no wall-clock check is
    // needed (QA-12).
    match probe_cli(script.to_str().unwrap(), std::time::Duration::from_secs(10)) {
        CliProbe::Output { success, stdout } => {
            assert!(success, "the tool ran to completion");
            assert_eq!(stdout.len() as u64, MAX_PROBE_OUTPUT_BYTES);
        }
        other => panic!("expected output, got {other:?}"),
    }
}

/// Run `f` with `CC_SWITCH_TEST_HOME` pointing at a fresh directory.
fn with_home<T>(f: impl FnOnce(&Path) -> T) -> T {
    let home = tempfile::tempdir().unwrap();
    let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    let out = f(home.path());
    match prev {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    out
}

fn find<'a>(checks: &'a [HealthCheck], id: &str) -> &'a HealthCheck {
    checks
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("missing check {id}: {checks:?}"))
}

#[test]
#[serial_test::serial]
fn live_config_checks_cover_every_registry_app() {
    with_home(|_| {
        let checks = live_config_checks();
        for entry in crate::services::app_registry::all() {
            let app = entry.app();
            let files = entry.paths().map(|p| p.files).unwrap_or_default();
            if files.is_empty() {
                let prefix = live_config_id(&app, Path::new(""));
                assert!(
                    checks.iter().any(|c| c.id == prefix),
                    "no live config check for {app:?}"
                );
            }
            for file in files {
                find(&checks, &live_config_id(&app, &file));
            }
        }
        for id in [
            "liveConfig.claude",
            "liveConfig.claudeMcp",
            "liveConfig.claudeDesktop",
            "liveConfig.codex",
            "liveConfig.codexAuth",
            "liveConfig.gemini",
            "liveConfig.geminiEnv",
            "liveConfig.grokbuild",
            "liveConfig.opencode",
            "liveConfig.openclaw",
            "liveConfig.hermes",
        ] {
            // Nothing exists in the empty home: every check is skipped.
            assert_eq!(find(&checks, id).status, CheckStatus::Skipped, "{id}");
        }
    });
}

#[test]
#[serial_test::serial]
fn grok_build_live_config_is_parsed() {
    with_home(|_| {
        let path = crate::grok_config::get_grok_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[models]\ndefault = \"g\"\n").unwrap();
        assert_eq!(
            find(&live_config_checks(), "liveConfig.grokbuild").status,
            CheckStatus::Ok
        );
        std::fs::write(&path, "[models\ndefault = ").unwrap();
        let c = live_config_checks();
        let c = find(&c, "liveConfig.grokbuild");
        assert_eq!(c.status, CheckStatus::Error);
        assert!(c.detail.contains("TOML"), "{}", c.detail);
    });
}

#[test]
#[serial_test::serial]
fn opencode_and_openclaw_live_configs_accept_json5() {
    with_home(|_| {
        for (id, path) in [
            (
                "liveConfig.opencode",
                crate::opencode_config::get_opencode_config_path(),
            ),
            (
                "liveConfig.openclaw",
                crate::openclaw_config::get_openclaw_config_path(),
            ),
        ] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // Comments and trailing commas are valid JSON5.
            std::fs::write(&path, "{\n  // comment\n  \"provider\": {},\n}\n").unwrap();
            assert_eq!(find(&live_config_checks(), id).status, CheckStatus::Ok);
            std::fs::write(&path, "{ \"provider\": ").unwrap();
            assert_eq!(find(&live_config_checks(), id).status, CheckStatus::Error);
        }
    });
}

#[test]
#[serial_test::serial]
fn hermes_live_config_is_parsed_as_yaml() {
    with_home(|_| {
        let path = crate::hermes_config::get_hermes_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Duplicate top-level keys are healed by the Hermes reader, so
        // they are not reported as broken.
        std::fs::write(&path, "model:\n  default: a\nmodel:\n  default: b\n").unwrap();
        assert_eq!(
            find(&live_config_checks(), "liveConfig.hermes").status,
            CheckStatus::Ok
        );
        std::fs::write(&path, "model: [unclosed\n").unwrap();
        assert_eq!(
            find(&live_config_checks(), "liveConfig.hermes").status,
            CheckStatus::Error
        );
    });
}

#[test]
fn claude_desktop_config_library_checks_every_json_file() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("configLibrary");
    assert_eq!(
        check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir).status,
        CheckStatus::Skipped
    );
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("a.json"), "{}").unwrap();
    std::fs::write(lib.join("notes.txt"), "not json").unwrap();
    let ok = check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir);
    assert_eq!(ok.status, CheckStatus::Ok);
    std::fs::write(lib.join("b.json"), "{oops").unwrap();
    let bad = check_live_file("liveConfig.claudeDesktop", &lib, LiveFormat::JsonDir);
    assert_eq!(bad.status, CheckStatus::Error);
    assert!(bad.detail.contains("b.json"), "{}", bad.detail);
    assert_eq!(
        live_format(&AppType::ClaudeDesktop, &lib),
        LiveFormat::JsonDir
    );
}

#[test]
fn gemini_env_file_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let env = dir.path().join(".env");
    assert_eq!(live_format(&AppType::Gemini, &env), LiveFormat::Dotenv);
    assert_eq!(
        live_config_id(&AppType::Gemini, &env),
        "liveConfig.geminiEnv"
    );
    std::fs::write(&env, "# c\nGEMINI_API_KEY=x\n").unwrap();
    assert_eq!(
        check_live_file("e", &env, LiveFormat::Dotenv).status,
        CheckStatus::Ok
    );
    std::fs::write(&env, "NOT A PAIR\n").unwrap();
    assert_eq!(
        check_live_file("e", &env, LiveFormat::Dotenv).status,
        CheckStatus::Error
    );
}

#[test]
#[serial_test::serial]
fn takeover_checks_follow_the_registry_including_grok_build() {
    with_home(|_| {
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        let svc = crate::services::proxy::ProxyService::new(db);
        let checks = takeover_checks(&svc, false);
        let expected: Vec<String> = crate::services::app_registry::all()
            .filter(|e| e.takeover().is_some())
            .map(|e| format!("takeover.{}", e.app().as_str()))
            .collect();
        let ids: Vec<&str> = checks.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, expected);
        assert!(ids.contains(&"takeover.grokbuild"));
        assert!(checks.iter().all(|c| c.status == CheckStatus::Ok));

        // A Grok Build live config pointing at the proxy while the proxy
        // is stopped is an error with the "start proxy" fix.
        let path = crate::grok_config::get_grok_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
                &path,
                "[models]\ndefault = \"g\"\n\n[model.\"g\"]\nmodel = \"g\"\nbase_url = \"http://127.0.0.1:15721/v1\"\nname = \"g\"\napi_key = \"PROXY_MANAGED\"\napi_backend = \"responses\"\ncontext_window = 1000\n",
            )
            .unwrap();
        let checks = takeover_checks(&svc, false);
        let grok = find(&checks, "takeover.grokbuild");
        assert_eq!(grok.status, CheckStatus::Error, "{}", grok.detail);
        assert_eq!(grok.fix.as_deref(), Some("startProxy"));
    });
}

#[test]
fn cli_checks_cover_every_managed_tool() {
    let ids: Vec<String> = cli_tools().into_iter().map(|(id, _)| id).collect();
    for tool in crate::commands::VALID_TOOLS {
        assert!(ids.contains(&format!("cli.{tool}")), "{tool}");
    }
    for id in [
        "cli.claude",
        "cli.codex",
        "cli.gemini",
        "cli.grok",
        "cli.opencode",
        "cli.openclaw",
        "cli.hermes",
    ] {
        assert!(ids.iter().any(|i| i == id), "{id}");
    }
}

#[test]
fn check_details_are_localized() {
    use crate::i18n::{with_lang, Lang};
    let en = with_lang(Lang::En, || {
        takeover_check(&AppType::GrokBuild, true, false)
    });
    let zh = with_lang(Lang::Zh, || {
        takeover_check(&AppType::GrokBuild, true, false)
    });
    let ja = with_lang(Lang::Ja, || {
        takeover_check(&AppType::GrokBuild, true, false)
    });
    assert!(en.detail.contains("proxy is not running"), "{}", en.detail);
    assert_ne!(en.detail, zh.detail);
    assert_ne!(en.detail, ja.detail);
    let en = with_lang(Lang::En, || {
        cli_version_check("cli.grok", CliProbe::NotInstalled)
    });
    assert_eq!(en.detail, "not installed");
    let zh_tw = with_lang(Lang::ZhTw, || proxy_running_check(true));
    assert_ne!(zh_tw.detail, "running");
    // No check detail falls back to the raw catalog key.
    for lang in Lang::ALL {
        let details = with_lang(lang, || {
            vec![
                proxy_running_check(false).detail,
                takeover_check(&AppType::Claude, false, false).detail,
                env_conflict_check("claude", Ok(vec![])).detail,
                cli_version_check(
                    "cli.codex",
                    CliProbe::Output {
                        success: false,
                        stdout: String::new(),
                    },
                )
                .detail,
            ]
        });
        for d in details {
            assert!(!d.starts_with("healthCheck."), "{lang:?}: {d}");
        }
    }
}

#[test]
fn health_check_catalog_keys_exist_in_every_backend_locale() {
    let src = include_str!("../health_check.rs");
    let keys: std::collections::BTreeSet<&str> = src
        .match_indices("\"healthCheck.")
        .map(|(i, _)| {
            let rest = &src[i + 1..];
            &rest[..rest.find('"').unwrap()]
        })
        .filter(|k| k.len() > "healthCheck.".len())
        .collect();
    assert!(keys.len() > 10);
    for (name, catalog) in [
        ("zh", include_str!("../../../locales/zh.json")),
        ("zh-TW", include_str!("../../../locales/zh-TW.json")),
        ("en", include_str!("../../../locales/en.json")),
        ("ja", include_str!("../../../locales/ja.json")),
    ] {
        let map: serde_json::Value = serde_json::from_str(catalog).unwrap();
        for key in &keys {
            assert!(map[*key].is_string(), "{name} is missing {key}");
        }
    }
}

#[test]
#[serial_test::serial]
fn every_check_id_has_an_english_label() {
    let mut ids: Vec<String> = vec![
        "proxy.running".into(),
        "proxy.port".into(),
        "database.integrity".into(),
    ];
    with_home(|_| {
        ids.extend(live_config_checks().into_iter().map(|c| c.id));
    });
    for entry in crate::services::app_registry::all() {
        if entry.takeover().is_some() {
            ids.push(format!("takeover.{}", entry.app().as_str()));
        }
    }
    for app in ["claude", "codex", "gemini"] {
        ids.push(format!("env.{app}"));
    }
    ids.extend(cli_tools().into_iter().map(|(id, _)| id));
    ids.extend(secret_files().into_iter().map(|(id, _)| id.to_string()));
    for (lang, src) in [
        ("en", include_str!("../../../../src/i18n/locales/en.json")),
        ("zh", include_str!("../../../../src/i18n/locales/zh.json")),
        (
            "zh-TW",
            include_str!("../../../../src/i18n/locales/zh-TW.json"),
        ),
        ("ja", include_str!("../../../../src/i18n/locales/ja.json")),
    ] {
        let catalog: serde_json::Value = serde_json::from_str(src).unwrap();
        let checks = &catalog["settings"]["health"]["checks"];
        for id in &ids {
            let mut node = checks;
            for part in id.split('.') {
                node = &node[part];
            }
            assert!(node.is_string(), "missing {lang} label for {id}");
        }
    }
}
