//! REF-01: one registry for everything CC Switch does with an app's live
//! configuration.
//!
//! Every [`AppType`] is generated from `apps::for_each_app!` together with
//! its `apps/<module>.rs` entry, which implements [`AppLiveConfig`]: reading
//! and writing its live config, proxy takeover (apply / detect / strip
//! placeholders), additive-mode provider sets, MCP projection and the
//! capability flags shown to the frontend. Services look an app up with
//! [`get`] (or `AppType::entry()`) instead of matching on `AppType`.
//!
//! Adding an app means one `apps/<module>.rs` plus one line in
//! `for_each_app!` (see CONTRIBUTING.md); the guard test below keeps generic
//! code from naming apps again.
#![allow(clippy::unwrap_used, clippy::expect_used)] // QA-03 baseline (scripts/check-rust-unwraps.sh)

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;

use crate::app_config::AppType;
use crate::app_config::MultiAppConfig;
use crate::apps::AppEntry;
use crate::error::AppError;
use crate::provider::Provider;
use crate::services::provider::live::registry::AppLive;
use crate::services::provider::live::AdditiveLive;
use crate::services::proxy::app_live::{TakeoverLive, TakeoverMode, TakeoverUrls};
use crate::services::proxy::ProxyService;

/// What an app supports, as exposed to the frontend (`get_app_capabilities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCapabilities {
    /// The local proxy can take over this app's live config.
    pub proxy_takeover: bool,
    /// Several providers coexist in the live config (additive mode).
    pub additive_mode: bool,
    /// The provider key can be chosen / renamed (additive-mode apps).
    pub provider_key_editable: bool,
    /// MCP servers are projected into this app.
    pub mcp: bool,
    /// Skills are installed for this app.
    pub skills: bool,
    /// A prompt file (CLAUDE.md / AGENTS.md / ...) is managed for this app.
    pub prompts: bool,
}

/// Where an app keeps its configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePaths {
    /// The app's configuration directory (opened by "open config folder").
    pub dir: PathBuf,
    /// Live config files CC Switch reads and writes.
    pub files: Vec<PathBuf>,
}

/// FIX-34: batched projection — `(id, Some(spec))` upserts, `(id, None)` removes.
pub(crate) type McpBatchFn = fn(&[(String, Option<Value>)]) -> Result<(), AppError>;

/// How MCP servers are projected into an app's live config.
#[derive(Clone, Copy)]
pub(crate) struct McpProjection {
    /// Write (or update) one server into the app's live config.
    pub sync_server: fn(&MultiAppConfig, &str, &Value) -> Result<(), AppError>,
    /// Remove one server from the app's live config.
    pub remove_server: fn(&str) -> Result<(), AppError>,
    /// Import the servers configured in the app into a scratch config.
    pub import: fn(&mut MultiAppConfig) -> Result<usize, AppError>,
    /// FIX-34: project many servers at once (`Some` = upsert, `None` =
    /// remove) with a single read and write of the live file. Apps without it
    /// fall back to `sync_server` / `remove_server` per server.
    pub apply_batch: Option<McpBatchFn>,
}

/// The single per-app interface.
pub(crate) trait AppLiveConfig: Sync {
    fn app(&self) -> AppType;
    fn capabilities(&self) -> AppCapabilities;
    /// Configuration directory and live config files of the app.
    fn paths(&self) -> Result<LivePaths, AppError>;

    /// Snapshot read / write and common-config handling.
    fn live(&self) -> &'static dyn AppLive;
    /// Proxy takeover behaviour; `None` when the proxy does not support the app.
    fn takeover(&self) -> Option<&'static dyn TakeoverLive>;
    /// Provider-set behaviour of additive-mode apps; `None` for switch-mode apps.
    fn additive(&self) -> Option<&'static dyn AdditiveLive>;
    /// MCP projection; `None` when CC Switch does not manage the app's MCP servers.
    fn mcp(&self) -> Option<McpProjection>;
    /// Directory skills are installed into (honours the settings override).
    fn skills_dir(&self) -> PathBuf;
    /// Base URL probed by the reachability check for `provider`.
    fn reachability_base_url(&self, provider: &Provider) -> Result<String, AppError>;

    // ── Conveniences over the parts above ──

    fn read_live(&self) -> Result<Value, AppError> {
        self.live().read_settings()
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        self.live().write_snapshot(provider)
    }

    fn apply_takeover(
        &self,
        svc: &ProxyService,
        urls: &TakeoverUrls,
        mode: TakeoverMode,
    ) -> Result<(), crate::services::proxy::ProxyServiceError> {
        match self.takeover() {
            Some(t) => t.apply_takeover(svc, urls, mode),
            None => Err(crate::services::proxy::app_live::unsupported()),
        }
    }

    /// Remove takeover placeholders from the live config (no-op without takeover).
    fn strip_placeholders(
        &self,
        svc: &ProxyService,
    ) -> Result<(), crate::services::proxy::ProxyServiceError> {
        match self.takeover() {
            Some(t) => t.cleanup_placeholders(svc),
            None => Ok(()),
        }
    }

    /// Whether the live config currently points at the proxy.
    fn is_taken_over(&self, svc: &ProxyService) -> bool {
        self.takeover()
            .and_then(|t| t.read(svc).ok().map(|c| t.has_proxy_placeholder(&c)))
            .unwrap_or(false)
    }

    /// Re-project enabled MCP servers into this app.
    fn sync_mcp(&self, state: &crate::store::AppState) -> Result<(), AppError> {
        if !self.capabilities().mcp {
            return Ok(());
        }
        crate::services::McpService::sync_enabled_for_app(state, &self.app())
    }
}

impl AppLiveConfig for AppEntry {
    fn app(&self) -> AppType {
        self.app.clone()
    }

    fn capabilities(&self) -> AppCapabilities {
        AppCapabilities {
            proxy_takeover: self.takeover.is_some(),
            additive_mode: self.additive.is_some(),
            provider_key_editable: self.additive.is_some(),
            mcp: self.mcp.is_some(),
            skills: self.skills,
            prompts: self.prompt_file.is_some(),
        }
    }

    fn paths(&self) -> Result<LivePaths, AppError> {
        (self.paths)()
    }

    fn live(&self) -> &'static dyn AppLive {
        self.live
    }

    fn takeover(&self) -> Option<&'static dyn TakeoverLive> {
        self.takeover
    }

    fn additive(&self) -> Option<&'static dyn AdditiveLive> {
        self.additive
    }

    fn mcp(&self) -> Option<McpProjection> {
        self.mcp
    }

    fn skills_dir(&self) -> PathBuf {
        (self.skills_dir)()
    }

    fn reachability_base_url(&self, provider: &Provider) -> Result<String, AppError> {
        (self.base_url)(provider)
    }
}

/// Look an app up. Total over `AppType`: every variant is generated from
/// `for_each_app!` together with its `ENTRY`.
pub(crate) fn get(app: &AppType) -> &'static dyn AppLiveConfig {
    app.entry()
}

/// Every registered app, in `AppType::all()` order.
pub(crate) fn all() -> impl Iterator<Item = &'static dyn AppLiveConfig> {
    AppType::ALL
        .iter()
        .map(|app| app.entry() as &dyn AppLiveConfig)
}

/// Capabilities of every app, keyed by `AppType::as_str()`.
pub fn capabilities_by_app() -> std::collections::BTreeMap<String, AppCapabilities> {
    all()
        .map(|a| (a.app().as_str().to_string(), a.capabilities()))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_every_app_exactly_once_and_is_consistent() {
        for app in AppType::all() {
            let entry = get(&app);
            assert_eq!(entry.app(), app);
            assert_eq!(entry.live().app(), app, "live impl for {app:?}");
            if let Some(t) = entry.takeover() {
                assert_eq!(t.app(), app, "takeover impl for {app:?}");
            }
            if let Some(a) = entry.additive() {
                assert_eq!(a.app(), app, "additive impl for {app:?}");
            }
            assert_eq!(
                entry.capabilities().additive_mode,
                app.is_additive_mode(),
                "{app:?}"
            );
            assert_eq!(app.entry().app, app, "entry of {app:?}");
            assert_eq!(
                AppType::all()
                    .filter(|a| a.as_str() == app.as_str())
                    .count(),
                1,
                "id of {app:?} is unique"
            );
            assert_eq!(
                app.as_str().parse::<AppType>().ok(),
                Some(app.clone()),
                "{app:?} parses from its id"
            );
            let json = serde_json::to_value(&app).unwrap();
            assert_eq!(json, Value::String(app.as_str().to_string()));
            assert_eq!(serde_json::from_value::<AppType>(json).unwrap(), app);
        }
    }

    /// The string tables generated from the entries keep every spelling the
    /// hand-written `AppType` serde / `FromStr` impls accepted.
    #[test]
    fn app_type_string_tables_match_the_legacy_spellings() {
        let serde_names = [
            ("claude", AppType::Claude),
            ("claude-desktop", AppType::ClaudeDesktop),
            ("claude_desktop", AppType::ClaudeDesktop),
            ("claudeDesktop", AppType::ClaudeDesktop),
            ("codex", AppType::Codex),
            ("gemini", AppType::Gemini),
            ("grokbuild", AppType::GrokBuild),
            ("opencode", AppType::OpenCode),
            ("openclaw", AppType::OpenClaw),
            ("hermes", AppType::Hermes),
        ];
        for (name, app) in serde_names {
            assert_eq!(
                serde_json::from_value::<AppType>(Value::String(name.into())).unwrap(),
                app,
                "{name}"
            );
        }
        assert!(serde_json::from_value::<AppType>(Value::String("Claude".into())).is_err());
        assert!(serde_json::from_value::<AppType>(Value::String("grok".into())).is_err());

        let parse_names = [
            ("claude", AppType::Claude),
            (" Claude ", AppType::Claude),
            ("claude-desktop", AppType::ClaudeDesktop),
            ("claude_desktop", AppType::ClaudeDesktop),
            ("claudedesktop", AppType::ClaudeDesktop),
            ("ClaudeDesktop", AppType::ClaudeDesktop),
            ("codex", AppType::Codex),
            ("gemini", AppType::Gemini),
            ("grokbuild", AppType::GrokBuild),
            ("grok-build", AppType::GrokBuild),
            ("grok_build", AppType::GrokBuild),
            ("grok", AppType::GrokBuild),
            ("opencode", AppType::OpenCode),
            ("openclaw", AppType::OpenClaw),
            ("HERMES", AppType::Hermes),
        ];
        for (name, app) in parse_names {
            assert_eq!(name.parse::<AppType>().unwrap(), app, "{name}");
        }
        assert!("cursor".parse::<AppType>().is_err());
        // The original apps keep their ids and order (new apps are appended).
        let ids: Vec<&str> = AppType::ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(
            ids[..8],
            [
                "claude",
                "claude-desktop",
                "codex",
                "gemini",
                "grokbuild",
                "opencode",
                "openclaw",
                "hermes"
            ]
        );
    }

    #[test]
    fn capability_flags_match_the_data_model() {
        // McpApps / SkillApps have one flag per app that supports the feature.
        let field_names =
            |v: Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        let mcp_apps =
            field_names(serde_json::to_value(crate::app_config::McpApps::default()).unwrap());
        let skill_apps =
            field_names(serde_json::to_value(crate::app_config::SkillApps::default()).unwrap());
        for app in AppType::all() {
            let caps = get(&app).capabilities();
            let name = app.as_str().to_string();
            assert_eq!(caps.mcp, mcp_apps.contains(&name), "mcp for {app:?}");
            assert_eq!(
                caps.skills,
                skill_apps.contains(&name),
                "skills for {app:?}"
            );
            assert_eq!(
                caps.prompts,
                crate::prompt_files::prompt_file_path(&app).is_ok(),
                "prompts for {app:?}"
            );
        }
    }

    /// The frontend reads the same table (src/config/appCapabilities.json);
    /// keep the two in lock-step.
    #[test]
    fn frontend_capability_table_matches() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/config/appCapabilities.json");
        let frontend: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read json"))
                .expect("parse json");
        let backend = serde_json::to_value(capabilities_by_app()).unwrap();
        assert_eq!(
            frontend,
            backend,
            "update src/config/appCapabilities.json to:\n{}",
            serde_json::to_string_pretty(&backend).unwrap()
        );
    }

    /// Characterization of the skills directories `SkillService` used before
    /// they moved into the registry (no settings override configured).
    #[test]
    #[serial_test::serial]
    fn skills_dirs_match_the_legacy_layout() {
        let home = crate::config::get_home_dir();
        let expected = [
            (AppType::Claude, home.join(".claude").join("skills")),
            (
                AppType::ClaudeDesktop,
                home.join(".claude-desktop").join("skills"),
            ),
            (AppType::Codex, home.join(".codex").join("skills")),
            (AppType::Gemini, home.join(".gemini").join("skills")),
            (AppType::GrokBuild, home.join(".grok").join("skills")),
            (
                AppType::OpenCode,
                home.join(".config").join("opencode").join("skills"),
            ),
            (AppType::OpenClaw, home.join(".openclaw").join("skills")),
            (
                AppType::Hermes,
                crate::hermes_config::get_hermes_dir().join("skills"),
            ),
        ];
        let overrides = [
            crate::settings::get_claude_override_dir(),
            crate::settings::get_codex_override_dir(),
            crate::settings::get_gemini_override_dir(),
            crate::settings::get_grok_override_dir(),
            crate::settings::get_opencode_override_dir(),
            crate::settings::get_openclaw_override_dir(),
            crate::settings::get_hermes_override_dir(),
        ];
        if overrides.iter().any(Option::is_some) {
            // Process-wide settings carry overrides here; that branch is
            // covered by skills_dir_override_wins.
            return;
        }
        for (app, dir) in expected {
            assert_eq!(get(&app).skills_dir(), dir, "{app:?}");
        }
    }

    #[test]
    fn skills_dir_override_wins() {
        use crate::apps::skills_dir_with_override;
        let custom = PathBuf::from("/custom/claude");
        assert_eq!(
            skills_dir_with_override(Some(custom.clone()), PathBuf::from("/default")),
            custom.join("skills")
        );
        assert_eq!(
            skills_dir_with_override(None, PathBuf::from("/default")),
            PathBuf::from("/default")
        );
    }

    /// `source` up to its inline `#[cfg(test)] mod x { .. }`. An out-of-line
    /// `#[cfg(test)] mod x;` declaration is skipped rather than taken as the
    /// end of production code (that used to hide most of `provider/mod.rs`).
    fn production_code(source: &str) -> &str {
        const MARKER: &str = "\n#[cfg(test)]\nmod ";
        let mut from = 0;
        while let Some(i) = source[from..].find(MARKER) {
            let at = from + i;
            let decl = at + MARKER.len();
            let line_end = source[decl..].find('\n').map_or(source.len(), |n| decl + n);
            if source[decl..line_end].trim_end().ends_with(';') {
                from = line_end;
                continue;
            }
            return &source[..at];
        }
        source
    }

    #[test]
    fn production_code_skips_out_of_line_test_modules() {
        let src = "a\n#[cfg(test)]\nmod tests;\nb\n#[cfg(test)]\nmod inline {\nc\n}\n";
        assert_eq!(production_code(src), "a\n#[cfg(test)]\nmod tests;\nb");
    }

    /// Where generic code still names a concrete app. Every finding is
    /// `(line, what)`; see [`app_dispatch_findings`].
    #[derive(Debug, PartialEq)]
    enum Finding {
        /// `AppType::X =>` / `AppType::X |`: a match arm on a concrete app.
        MatchArm(usize),
        /// `matches!(.., AppType::X ..)`: a per-app check.
        Matches(usize),
        /// `== AppType::X`, `AppType::X !=`, `if let AppType::X`.
        Comparison(usize),
        /// Three or more different apps named within a few lines: an
        /// if-chain or a hand-written list of apps.
        AppList(usize),
        /// REF-21: an app id string compared with an app value
        /// (`app_type == "codex"`, `matches!(app, "codex" | ..)`).
        IdString(usize),
        /// REF-21: a `match` arm on an app id string (`"claude" =>`,
        /// `"codex" | "gemini" =>`), whatever the subject is called.
        IdMatchArm(usize),
    }

    /// The text of the operand right before `end` (an identifier path,
    /// possibly with `&`, `*`, `.`, `()` and `::`).
    fn operand_before(code: &str, end: usize) -> &str {
        let text = code[..end].trim_end();
        let start = text
            .rfind(|c: char| !(c.is_alphanumeric() || "_.&*():".contains(c)))
            .map_or(0, |i| i + 1);
        &text[start..]
    }

    fn operand_after(code: &str, start: usize) -> &str {
        let text = code[start..].trim_start();
        let end = text
            .find(|c: char| !(c.is_alphanumeric() || "_.&*():".contains(c)))
            .unwrap_or(text.len());
        &text[..end]
    }

    fn names_an_app(operand: &str) -> bool {
        operand.to_ascii_lowercase().contains("app")
    }

    /// REF-21: app ids written as string literals and compared with
    /// something that holds an app id.
    fn app_id_string_findings(code: &str, ids: &[&str]) -> Vec<Finding> {
        let line_of = |offset: usize| code[..offset].matches('\n').count() + 1;
        let mut findings = Vec::new();
        for id in ids {
            let literal = format!("\"{id}\"");
            for (at, _) in code.match_indices(&literal) {
                let end = at + literal.len();
                let before = code[..at].trim_end();
                let after = code[end..].trim_start();
                let compared = if before.ends_with("==") || before.ends_with("!=") {
                    names_an_app(operand_before(code, before.len() - 2))
                } else if after.starts_with("==") || after.starts_with("!=") {
                    let op_end = code.len() - after.len() + 2;
                    names_an_app(operand_after(code, op_end))
                } else {
                    false
                };
                // Inside `matches!(<subject>, ...)` on an app.
                let in_matches = code[..at].rfind("matches!(").is_some_and(|open| {
                    let inside = &code[open + "matches!(".len()..at];
                    let depth =
                        inside.matches('(').count() as i64 - inside.matches(')').count() as i64;
                    depth >= 0
                        && inside
                            .split(',')
                            .next()
                            .is_some_and(|subject| names_an_app(subject) && inside.contains(','))
                });
                if compared || in_matches {
                    findings.push(Finding::IdString(line_of(at)));
                } else if !inside_matches_macro(code, at)
                    && (after.starts_with("=>")
                        || (after.starts_with('|') && !after.starts_with("||")))
                {
                    // A string literal followed by `=>` or a single `|` is a
                    // match pattern (string literals have no `|` operator).
                    findings.push(Finding::IdMatchArm(line_of(at)));
                }
            }
        }
        findings.sort_by_key(|f| match f {
            Finding::IdString(line) | Finding::IdMatchArm(line) => *line,
            _ => 0,
        });
        findings.dedup();
        findings
    }

    /// Whether `at` lies inside the arguments of a `matches!( .. )` call
    /// (whose subject decides whether it is app dispatch, see
    /// [`app_id_string_findings`]).
    fn inside_matches_macro(code: &str, at: usize) -> bool {
        code[..at].rfind("matches!(").is_some_and(|open| {
            let inside = &code[open + "matches!(".len()..at];
            inside.matches('(').count() >= inside.matches(')').count()
        })
    }

    /// REF-21: the guard catches match arms on app id strings, crate-wide.
    #[test]
    fn app_id_string_match_arms_are_detected() {
        let ids: Vec<&str> = AppType::all().map(|a| a.entry().id).collect();
        let planted = "\
fn a(tool: &str) -> u8 {
    match tool {
        \"claude\" => 1,
        \"codex\" | \"gemini\" => 2,
        _ => 0,
    }
}
";
        assert_eq!(
            app_id_string_findings(planted, &ids),
            // One finding per line.
            vec![Finding::IdMatchArm(3), Finding::IdMatchArm(4)]
        );
        let unrelated = "\
fn b(t: ProviderType) -> &'static str { match t { ProviderType::Codex => \"codex\", _ => \"x\" } }
fn c(format: &str) -> bool { matches!(format, \"claude\" | \"messages\") }
fn d(a: bool) -> &'static str { if a || \"codex\".is_empty() { \"claude\" } else { \"y\" } }
";
        assert!(app_id_string_findings(unrelated, &ids).is_empty());
    }

    /// REF-21 AC: the guard catches a planted `"codex" ==` and the other
    /// string forms, and leaves non-app strings alone.
    #[test]
    fn app_id_string_comparisons_are_detected() {
        let ids: Vec<&str> = AppType::all().map(|a| a.entry().id).collect();
        let planted = "\
fn a(app_type: &str) -> bool {
    \"codex\" == app_type
}
fn b(app: &AppType) -> bool { app.as_str() != \"claude-desktop\" }
fn c(log: &Log) -> bool { matches!(log.app_type.as_str(), \"gemini\" | \"grokbuild\") }
";
        assert_eq!(
            app_id_string_findings(planted, &ids),
            vec![
                Finding::IdString(2),
                Finding::IdString(4),
                Finding::IdString(5),
            ]
        );
        let unrelated = "\
fn e(client_format: &str) -> bool { client_format == \"codex\" }
fn f(t: ProviderType) -> &'static str { match t { ProviderType::Codex => \"codex\" } }
const NAME: &str = \"claude\";
";
        assert!(app_id_string_findings(unrelated, &ids).is_empty());
    }

    /// `code` with `//` comments (incl. doc comments) blanked out, so prose
    /// that names apps is not taken for dispatch. Line numbers are kept.
    fn without_line_comments(code: &str) -> String {
        code.lines()
            .map(|line| match line.find("//") {
                Some(at) if !line[..at].contains('"') => &line[..at],
                _ => line,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn line_comments_are_not_scanned() {
        let variants: Vec<String> = AppType::all().map(|a| format!("{a:?}")).collect();
        let code = "// matches!(app, AppType::Codex)\n/// AppType::Claude => 1\nlet x = 1; // == AppType::Gemini\n";
        let stripped = without_line_comments(code);
        assert_eq!(stripped.lines().count(), 3);
        assert!(app_dispatch_findings(&stripped, &variants, true).is_empty());
        assert_eq!(
            app_dispatch_findings(code, &variants, false).len(),
            3,
            "unstripped, all three would count"
        );
    }

    /// Lines within which naming three different apps counts as a list.
    const APP_LIST_WINDOW: usize = 15;

    /// Every `AppType::<Variant>` in `code`: (byte offset, end offset, variant).
    fn app_mentions<'a>(code: &str, variants: &'a [String]) -> Vec<(usize, usize, &'a str)> {
        let mut found = Vec::new();
        for (at, _) in code.match_indices("AppType::") {
            let rest = &code[at + "AppType::".len()..];
            let ident_len = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            let ident = &rest[..ident_len];
            if let Some(v) = variants.iter().find(|v| v.as_str() == ident) {
                found.push((at, at + "AppType::".len() + ident_len, v.as_str()));
            }
        }
        found
    }

    /// Scan production code for per-app dispatch: match arms, `matches!`,
    /// comparisons on concrete apps, and lists / if-chains naming several apps.
    fn app_dispatch_findings(code: &str, variants: &[String], check_lists: bool) -> Vec<Finding> {
        let line_of = |offset: usize| code[..offset].matches('\n').count() + 1;
        let mentions = app_mentions(code, variants);
        let mut findings = Vec::new();

        // Spans of every `matches!( .. )` invocation.
        let mut matches_spans = Vec::new();
        for (at, _) in code.match_indices("matches!(") {
            let open = at + "matches!".len();
            let mut depth = 0usize;
            for (i, c) in code[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            matches_spans.push(at..open + i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }

        for &(start, end, _) in &mentions {
            let before = code[..start].trim_end();
            let after = code[end..].trim_start();
            let line = line_of(start);
            if matches_spans.iter().any(|span| span.contains(&start)) {
                findings.push(Finding::Matches(line));
            } else if after.starts_with("=>")
                || (after.starts_with('|') && !after.starts_with("||"))
            {
                findings.push(Finding::MatchArm(line));
            } else if before.ends_with("==")
                || before.ends_with("!=")
                || before.ends_with("== &")
                || before.ends_with("!= &")
                || after.starts_with("==")
                || after.starts_with("!=")
                || before.ends_with("if let")
                || before.ends_with("if let Some(")
            {
                findings.push(Finding::Comparison(line));
            }
        }

        if check_lists {
            let lines: Vec<(usize, &str)> = mentions
                .iter()
                .map(|&(start, _, v)| (line_of(start), v))
                .collect();
            let mut next_free_line = 0;
            for (i, &(line, _)) in lines.iter().enumerate() {
                if line < next_free_line {
                    continue;
                }
                let mut names: Vec<&str> = lines[i..]
                    .iter()
                    .take_while(|(l, _)| *l < line + APP_LIST_WINDOW)
                    .map(|&(_, v)| v)
                    .collect();
                names.sort_unstable();
                names.dedup();
                if names.len() >= 3 {
                    findings.push(Finding::AppList(line));
                    next_free_line = line + APP_LIST_WINDOW;
                }
            }
        }
        findings
    }

    #[test]
    fn app_dispatch_findings_detect_each_pattern() {
        let variants: Vec<String> = AppType::all().map(|a| format!("{a:?}")).collect();
        let dispatch = "\
fn a(app: &AppType) -> u8 {
    match app {
        AppType::Claude | AppType::ClaudeDesktop => 1,
        _ => 0,
    }
}
fn b(app: &AppType) -> bool {
    matches!(
        app,
        AppType::Codex
    ) || *app == AppType::Gemini
}
fn c(app: &AppType) -> bool {
    if let AppType::Hermes = app { return true; }
    app.entry().skills || app == &AppType::OpenClaw
}
";
        assert_eq!(
            app_dispatch_findings(dispatch, &variants, false),
            vec![
                Finding::MatchArm(3),
                Finding::MatchArm(3),
                Finding::Matches(10),
                Finding::Comparison(11),
                Finding::Comparison(14),
                Finding::Comparison(15),
            ]
        );

        let if_chain = "\
fn c(apps: &McpApps) {
    if apps.claude { f(&AppType::Claude) }
    if apps.codex { f(&AppType::Codex) }
    if apps.hermes { f(&AppType::Hermes) }
}
";
        assert_eq!(
            app_dispatch_findings(if_chain, &variants, true),
            vec![Finding::AppList(2)]
        );
        assert!(app_dispatch_findings(if_chain, &variants, false).is_empty());

        // Naming one app (an app-specific feature, a test fixture) is not dispatch.
        let single = "fn d() -> &'static str { AppType::OpenCode.as_str() }\n";
        assert!(app_dispatch_findings(single, &variants, true).is_empty());
    }

    /// REF-01 AC: adding an app needs one per-app module plus one registry
    /// line. So generic code — anywhere in the crate, not only `services/` —
    /// must not dispatch on concrete apps: no match arms, `matches!` or
    /// comparisons on `AppType::X`, and no if-chains / hand-written lists
    /// naming several apps. Per-app facts and behaviour live in
    /// `apps/<app>.rs` and the trait implementations it points at.
    #[test]
    fn generic_code_does_not_dispatch_on_concrete_apps() {
        /// The registry itself and the per-app modules.
        const REGISTRY_MODULES: [&str; 2] = ["apps/", "services/app_registry.rs"];
        /// Modules holding the `AppLive` / `AdditiveLive` implementations of
        /// several apps side by side: each impl names its own app, so only
        /// the app-list rule is waived (they may still not dispatch).
        const IMPLEMENTATION_MODULES: [&str; 2] = [
            "services/provider/live.rs",
            "services/provider/live/registry.rs",
        ];
        /// Feature-scoped app sets that are not per-app dispatch.
        const FEATURE_SCOPED_LISTS: [(&str, &str); 1] = [(
            "services/profile.rs",
            "ProfileScope ↔ AppType table: profiles exist for Claude, Claude Desktop and Codex only",
        )];
        /// REF-21: modules allowed to compare / match app id strings.
        const STRING_ID_EXEMPT: [(&str, &str); 12] = [
            (
                "deeplink/parser.rs",
                "the deep-link wire format accepts a fixed set of app ids",
            ),
            (
                "deeplink/mcp.rs",
                "the MCP deep-link wire format names target apps (incl. the `grok` alias)",
            ),
            (
                "services/profile.rs",
                "ProfileScope parsing: profiles exist for Claude, Claude Desktop and Codex only",
            ),
            (
                "commands/config.rs",
                "snippet validation by config syntax (JSON vs TOML), keyed by the same ids as omo",
            ),
            (
                "commands/misc/tool_installations.rs",
                "CLI tool names (claude, codex, grok, ...), not app ids",
            ),
            (
                "commands/misc/tool_versions.rs",
                "CLI tool names (claude, codex, grok, ...), not app ids",
            ),
            (
                "commands/misc/tool_lifecycle.rs",
                "CLI tool names (claude, codex, grok, ...), not app ids",
            ),
            (
                "database/dao/proxy.rs",
                "per-app proxy_config seed defaults, kept in step with the schema.rs seed",
            ),
            (
                "session_manager/mod.rs",
                "match arms on app ids: batch R2 is moving these onto the registry",
            ),
            (
                "services/subscription.rs",
                "match arms on app ids: batch R2 is moving these onto the registry",
            ),
            (
                "services/env_checker.rs",
                "match arms on app ids: batch R2 is moving these onto the registry",
            ),
            (
                "deeplink/provider.rs",
                "match arms on app ids: batch R2 is moving these onto the registry",
            ),
        ];
        let ids: Vec<&str> = AppType::all().map(|a| a.entry().id).collect();

        let variants: Vec<String> = AppType::all().map(|a| format!("{a:?}")).collect();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root.clone()];
        let mut offenders = Vec::new();
        let mut scanned = 0;
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("read src dir") {
                let path = entry.expect("dir entry").path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|n| n != "tests") {
                        stack.push(path);
                    }
                    continue;
                }
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if !rel.ends_with(".rs")
                    || rel.ends_with("tests.rs")
                    || REGISTRY_MODULES.iter().any(|m| rel.starts_with(m))
                {
                    continue;
                }
                scanned += 1;
                let source = std::fs::read_to_string(&path).expect("read source");
                let check_lists = !IMPLEMENTATION_MODULES.contains(&rel.as_str())
                    && !FEATURE_SCOPED_LISTS.iter().any(|(m, _)| *m == rel);
                let code = without_line_comments(production_code(&source));
                for finding in app_dispatch_findings(&code, &variants, check_lists) {
                    offenders.push(format!("{rel}: {finding:?}"));
                }
                if !STRING_ID_EXEMPT.iter().any(|(m, _)| *m == rel) {
                    for finding in app_id_string_findings(&code, &ids) {
                        offenders.push(format!("{rel}: {finding:?}"));
                    }
                }
            }
        }
        assert!(scanned > 100, "scanned only {scanned} files");
        assert!(
            offenders.is_empty(),
            "generic code dispatches on concrete apps; move the per-app part into \
             apps/<app>.rs (an AppEntry fact or an AppLive / TakeoverLive / AdditiveLive \
             hook) and look it up through the registry:\n{}",
            offenders.join("\n")
        );
    }
}
