//! MCP projection round-trip matrix: unified spec -> app live config -> unified spec.
//!
//! Every cell of the (app x fixture) matrix upserts one fixture enabled only for
//! that app (which projects it into the app's live file), deletes the database
//! row while leaving the live entry in place, re-imports from the app and
//! compares the re-imported spec with [`expected_after_roundtrip`].
//!
//! `expected_after_roundtrip` is the per-app normalisation table. Every cell
//! where the spec does not come back unchanged carries a comment tagged
//! - `FORMAT`: the target config format has no place for the field (or does not
//!   record it), so the loss is inherent to projecting into that app;
//! - `BUG`: the format would round-trip the spec, but CC Switch's converter
//!   loses or adds something. These are documented as-is, not fixed here.
//!
//! When a change intentionally alters a projection, update only the affected
//! rows here and say why in the comment.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use serde_json::{json, Value};

use cc_switch_lib::{
    update_settings, AppError, AppSettings, AppState, AppType, McpApps, McpServer, McpService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum App {
    Claude,
    Codex,
    Gemini,
    GrokBuild,
    OpenCode,
    Hermes,
}

impl App {
    const ALL: [App; 6] = [
        App::Claude,
        App::Codex,
        App::Gemini,
        App::GrokBuild,
        App::OpenCode,
        App::Hermes,
    ];

    fn app_type(self) -> AppType {
        match self {
            App::Claude => AppType::Claude,
            App::Codex => AppType::Codex,
            App::Gemini => AppType::Gemini,
            App::GrokBuild => AppType::GrokBuild,
            App::OpenCode => AppType::OpenCode,
            App::Hermes => AppType::Hermes,
        }
    }

    /// Live file the app's MCP servers are projected into, relative to the test HOME.
    fn live_path(self, home: &Path) -> PathBuf {
        match self {
            App::Claude => home.join(".claude.json"),
            App::Codex => home.join(".codex").join("config.toml"),
            App::Gemini => home.join(".gemini").join("settings.json"),
            App::GrokBuild => home.join(".grok").join("config.toml"),
            App::OpenCode => home.join(".config").join("opencode").join("opencode.json"),
            App::Hermes => home.join(".hermes").join("config.yaml"),
        }
    }

    fn import(self, state: &AppState) -> Result<usize, AppError> {
        match self {
            App::Claude => McpService::import_from_claude(state),
            App::Codex => McpService::import_from_codex(state),
            App::Gemini => McpService::import_from_gemini(state),
            App::GrokBuild => McpService::import_from_grokbuild(state),
            App::OpenCode => McpService::import_from_opencode(state),
            App::Hermes => McpService::import_from_hermes(state),
        }
    }

    fn only_enabled(self) -> McpApps {
        let mut apps = McpApps::default();
        apps.set_enabled_for(&self.app_type(), true);
        apps
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fixture {
    /// stdio server with args (including a non-string one), env and cwd.
    Stdio,
    /// Streamable HTTP server with headers.
    Http,
    /// SSE server with headers.
    Sse,
    /// stdio server carrying a field outside the core schema.
    StdioExtension,
}

impl Fixture {
    const ALL: [Fixture; 4] = [
        Fixture::Stdio,
        Fixture::Http,
        Fixture::Sse,
        Fixture::StdioExtension,
    ];

    fn slug(self) -> &'static str {
        match self {
            Fixture::Stdio => "stdio",
            Fixture::Http => "http",
            Fixture::Sse => "sse",
            Fixture::StdioExtension => "stdio-ext",
        }
    }

    // Commands deliberately avoid npx/npm/node & co.: on Windows the Claude
    // projection rewrites those to `cmd /c <cmd>`, which is platform-specific
    // and covered by the unit tests in claude_mcp.rs.
    fn spec(self) -> Value {
        match self {
            Fixture::Stdio => json!({
                "type": "stdio",
                "command": "python3",
                "args": ["-m", "acme_mcp_server", "--port", 8080],
                "env": { "ACME_TOKEN": "secret-token", "ACME_REGION": "eu" },
                "cwd": "/srv/acme"
            }),
            Fixture::Http => json!({
                "type": "http",
                "url": "https://mcp.example.com/mcp",
                "headers": { "Authorization": "Bearer http-token", "X-Trace": "roundtrip" }
            }),
            Fixture::Sse => json!({
                "type": "sse",
                "url": "https://mcp.example.com/sse",
                "headers": { "Authorization": "Bearer sse-token" }
            }),
            Fixture::StdioExtension => json!({
                "type": "stdio",
                "command": "acme-mcp",
                "args": ["serve"],
                "startup_timeout_sec": 30
            }),
        }
    }
}

/// The spec `import_from_<app>` yields after `fixture` was projected into `app`.
fn expected_after_roundtrip(app: App, fixture: Fixture) -> Value {
    let mut spec = fixture.spec();
    let obj = spec.as_object_mut().expect("fixture spec is an object");

    match (app, fixture) {
        // ~/.claude.json stores the unified spec verbatim.
        (App::Claude, Fixture::Stdio)
        | (App::Claude, Fixture::Http)
        | (App::Claude, Fixture::Sse)
        | (App::Claude, Fixture::StdioExtension) => {}

        (App::Codex, Fixture::Stdio) => {
            // FORMAT: Codex `args` is a list of strings; json_server_to_toml_table
            // and import_from_codex both keep only string elements (codex.rs).
            obj.insert("args".into(), json!(["-m", "acme_mcp_server", "--port"]));
        }
        // `type`, `headers` <-> `[http_headers]` and unknown fields survive the
        // TOML round trip (the explicit `type` key is written and read back).
        (App::Codex, Fixture::Http)
        | (App::Codex, Fixture::Sse)
        | (App::Codex, Fixture::StdioExtension) => {}

        // Gemini drops `type` on write and re-infers it on read (`command` ->
        // stdio, `httpUrl` -> http, `url` -> sse), so the transport survives, and
        // no `timeout` is written when the spec has no timeout field.
        (App::Gemini, Fixture::Stdio)
        | (App::Gemini, Fixture::Http)
        | (App::Gemini, Fixture::Sse) => {}
        (App::Gemini, Fixture::StdioExtension) => {
            // FORMAT: Gemini CLI only has a single `timeout` in ms; the writer folds
            // the Claude/Codex `*_timeout_{sec,ms}` keys into it (max wins) and the
            // reader keeps the Gemini-native key (gemini_mcp.rs to_gemini_spec), so
            // which timeout the value came from cannot be recovered.
            obj.remove("startup_timeout_sec");
            obj.insert("timeout".into(), json!(30_000));
        }

        (App::GrokBuild, Fixture::Stdio) => {
            // FORMAT: Grok reuses the Codex TOML converter, whose string-only `args`
            // drops non-string elements (grokbuild.rs -> codex.rs).
            obj.insert("args".into(), json!(["-m", "acme_mcp_server", "--port"]));
        }
        // Grok has no `type`; url-only entries are read back as http, which matches.
        (App::GrokBuild, Fixture::Http) => {}
        (App::GrokBuild, Fixture::Sse) => {
            // FORMAT: Grok infers the transport from `command`/`url` and has no way
            // to say sse; the writer drops `type` and the reader defaults url-only
            // entries to http (grokbuild.rs toml_server_to_json).
            obj.insert("type".into(), json!("http"));
        }
        // Unknown keys pass through the TOML table both ways.
        (App::GrokBuild, Fixture::StdioExtension) => {}

        (App::OpenCode, Fixture::Stdio) => {
            // FORMAT: OpenCode `local` servers have no working-directory field;
            // convert_to_opencode_format only emits command[]/environment/enabled.
            // Non-string args survive inside the `command` array.
            obj.remove("cwd");
        }
        (App::OpenCode, Fixture::Http) => {
            // FORMAT: OpenCode `remote` does not record the transport; the reader
            // maps every remote entry to sse (opencode.rs convert_from_opencode_format).
            obj.insert("type".into(), json!("sse"));
        }
        (App::OpenCode, Fixture::Sse) => {}
        (App::OpenCode, Fixture::StdioExtension) => {
            // FORMAT: OpenCode's schema is closed (type/command/environment/enabled/
            // timeout), so the projection whitelists known keys and drops the rest.
            obj.remove("startup_timeout_sec");
        }

        (App::Hermes, Fixture::Stdio) => {
            // FORMAT: the Hermes stdio mapping is command/args/env only (hermes.rs
            // module docs), so `cwd` is not written.
            obj.remove("cwd");
        }
        (App::Hermes, Fixture::Http) => {
            // FORMAT: Hermes has no `type`; the reader defaults url entries to sse
            // (hermes.rs convert_from_hermes_format), unlike Grok, which picks http.
            obj.insert("type".into(), json!("sse"));
        }
        (App::Hermes, Fixture::Sse) => {}
        (App::Hermes, Fixture::StdioExtension) => {
            // FORMAT: the projection whitelists core keys; Hermes-only keys
            // (`timeout`, `connect_timeout`, ...) are stripped on import, and unified
            // extension fields are never written.
            obj.remove("startup_timeout_sec");
        }
    }

    spec
}

fn setup_app_dirs(home: &Path) {
    let hermes_dir = home.join(".hermes");

    // The directories each app's should_sync_*_mcp() checks.
    for dir in [
        home.join(".claude"),
        home.join(".codex"),
        home.join(".gemini"),
        home.join(".grok"),
        home.join(".config").join("opencode"),
        hermes_dir.clone(),
    ] {
        fs::create_dir_all(&dir).expect("create app config dir");
    }

    // Pin Hermes to ~/.hermes on every platform (its Windows default is
    // %LOCALAPPDATA%\hermes) so App::live_path holds and writes stay in the
    // test HOME.
    update_settings(AppSettings {
        hermes_config_dir: Some(hermes_dir.to_string_lossy().into_owned()),
        ..AppSettings::default()
    })
    .expect("pin hermes config dir to test HOME");
}

fn roundtrip_cell(state: &AppState, home: &Path, app: App, fixture: Fixture) -> Option<String> {
    let id = format!("rt-{}-{}", app.app_type().as_str(), fixture.slug());
    let label = format!("{app:?} x {fixture:?} ({id})");

    let server = McpServer {
        id: id.clone(),
        name: id.clone(),
        server: fixture.spec(),
        apps: app.only_enabled(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    };
    McpService::upsert_server(state, server)
        .unwrap_or_else(|err| panic!("{label}: upsert failed: {err}"));

    let live_path = app.live_path(home);
    let live = fs::read_to_string(&live_path).unwrap_or_else(|err| {
        panic!(
            "{label}: live file {} missing after upsert: {err}",
            live_path.display()
        )
    });
    assert!(
        live.contains(&id),
        "{label}: {} does not contain the projected entry:\n{live}",
        live_path.display()
    );

    // Drop only the database row so the live entry is what gets re-imported.
    state
        .db
        .delete_mcp_server(&id)
        .unwrap_or_else(|err| panic!("{label}: delete db row failed: {err}"));

    app.import(state)
        .unwrap_or_else(|err| panic!("{label}: import failed: {err}"));

    let servers = state.db.get_all_mcp_servers().expect("read mcp servers");
    let Some(imported) = servers.get(&id) else {
        return Some(format!(
            "{label}: not re-imported from {}",
            live_path.display()
        ));
    };

    let mut problems = Vec::new();
    let expected = expected_after_roundtrip(app, fixture);
    if imported.server != expected {
        problems.push(format!(
            "spec mismatch\n  expected: {}\n  actual:   {}",
            serde_json::to_string(&expected).unwrap(),
            serde_json::to_string(&imported.server).unwrap()
        ));
    }
    if imported.apps != app.only_enabled() {
        problems.push(format!(
            "apps mismatch: expected only {app:?}, got {:?}",
            imported.apps
        ));
    }
    if imported.name != id {
        problems.push(format!("name mismatch: {}", imported.name));
    }

    if problems.is_empty() {
        None
    } else {
        Some(format!("{label}: {}", problems.join("; ")))
    }
}

fn assert_app_roundtrips(app: App) {
    let _guard = test_mutex().lock().unwrap_or_else(PoisonError::into_inner);
    reset_test_fs();
    let home = ensure_test_home();
    setup_app_dirs(home);

    let state = create_test_state().expect("create test state");

    let failures: Vec<String> = Fixture::ALL
        .into_iter()
        .filter_map(|fixture| roundtrip_cell(&state, home, app, fixture))
        .collect();

    let _ = update_settings(AppSettings::default());

    assert!(
        failures.is_empty(),
        "MCP round trip through {app:?} diverged from expected_after_roundtrip:\n{}",
        failures.join("\n")
    );
}

#[test]
fn mcp_roundtrip_claude() {
    assert_app_roundtrips(App::Claude);
}

#[test]
fn mcp_roundtrip_codex() {
    assert_app_roundtrips(App::Codex);
}

#[test]
fn mcp_roundtrip_gemini() {
    assert_app_roundtrips(App::Gemini);
}

#[test]
fn mcp_roundtrip_grokbuild() {
    assert_app_roundtrips(App::GrokBuild);
}

#[test]
fn mcp_roundtrip_opencode() {
    assert_app_roundtrips(App::OpenCode);
}

#[test]
fn mcp_roundtrip_hermes() {
    assert_app_roundtrips(App::Hermes);
}

/// A new MCP-capable app must get a column in this matrix.
#[test]
fn matrix_covers_every_mcp_capable_app() {
    for app_type in AppType::all() {
        let mut apps = McpApps::default();
        apps.set_enabled_for(&app_type, true);
        if apps.is_enabled_for(&app_type) {
            assert!(
                App::ALL.iter().any(|app| app.app_type() == app_type),
                "{} supports MCP but has no row in the round-trip matrix",
                app_type.as_str()
            );
        }
    }
}
