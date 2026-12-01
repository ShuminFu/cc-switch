//! Prompt variables (CA-13): `{{name}}` / `{{name|default}}` placeholders.
//!
//! Only prompts marked as templates are rendered, at write time; the library
//! and its version history keep the template. Values come from (first wins)
//! the active project's `[variables]` in `.cc-switch.toml`, the global
//! variables, the built-ins (`date`, `app`, `project_name`, `project_dir`)
//! and finally the placeholder's own default. `\{{` writes a literal `{{`.
//! An unknown variable without a default blocks the write with
//! `prompt.unknown_variables`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::error::AppError;

pub const GLOBAL_VARS_KEY: &str = "prompt_variables";
pub const PROJECT_CONTEXT_KEY: &str = "prompt_project_context";

/// The project whose variables apply (set when a project is activated).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContext {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub dir: Option<String>,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Walk the template, calling `f(name, default)` for each placeholder; its
/// return value replaces the placeholder (`None` keeps the text).
fn scan(template: &str, mut f: impl FnMut(&str, Option<&str>) -> Option<String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(pos) = rest.find("{{") {
        if pos > 0 && rest[..pos].ends_with('\\') {
            out.push_str(&rest[..pos - 1]);
            out.push_str("{{");
            rest = &rest[pos + 2..];
            continue;
        }
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[pos..]);
            return out;
        };
        let inner = &after[..end];
        let (name, default) = match inner.split_once('|') {
            Some((n, d)) => (n.trim(), Some(d.trim())),
            None => (inner.trim(), None),
        };
        if valid_name(name) && !inner.contains('\n') {
            match f(name, default) {
                Some(value) => out.push_str(&value),
                None => out.push_str(&rest[pos..pos + 2 + end + 2]),
            }
        } else {
            out.push_str(&rest[pos..pos + 2 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Render with `vars`; unknown names without a default are returned.
pub fn render_with(template: &str, vars: &BTreeMap<String, String>) -> Result<String, Vec<String>> {
    let mut unknown: Vec<String> = Vec::new();
    let rendered = scan(template, |name, default| match vars.get(name) {
        Some(v) => Some(v.clone()),
        None => match default {
            Some(d) => Some(d.to_string()),
            None => {
                if !unknown.iter().any(|n| n == name) {
                    unknown.push(name.to_string());
                }
                None
            }
        },
    });
    if unknown.is_empty() {
        Ok(rendered)
    } else {
        Err(unknown)
    }
}

pub fn unknown_error(names: &[String]) -> AppError {
    let list = names.join(", ");
    AppError::localized(
        "prompt.unknown_variables",
        format!("提示词包含未定义的变量：{list}（在“变量”中定义，或写成 {{{{name|默认值}}}}）"),
        format!("The prompt uses undefined variables: {list} (define them under Variables, or write {{{{name|default}}}})"),
    )
}

pub fn global_variables(db: &Database) -> BTreeMap<String, String> {
    db.get_setting(GLOBAL_VARS_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn set_global_variables(
    db: &Database,
    vars: &BTreeMap<String, String>,
) -> Result<(), AppError> {
    if let Some(bad) = vars.keys().find(|k| !valid_name(k)) {
        return Err(AppError::localized(
            "prompt.invalid_variable_name",
            format!("变量名无效：{bad}"),
            format!("Invalid variable name: {bad}"),
        ));
    }
    let text = serde_json::to_string(vars).map_err(|e| AppError::JsonSerialize { source: e })?;
    db.set_setting(GLOBAL_VARS_KEY, &text)
}

pub fn project_context(db: &Database) -> Option<ProjectContext> {
    db.get_setting(PROJECT_CONTEXT_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn set_project_context(db: &Database, ctx: &ProjectContext) -> Result<(), AppError> {
    let text = serde_json::to_string(ctx).map_err(|e| AppError::JsonSerialize { source: e })?;
    db.set_setting(PROJECT_CONTEXT_KEY, &text)
}

/// All values for rendering a prompt into `app`'s file.
pub fn variables_for(db: &Database, app: &str) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    vars.insert(
        "date".to_string(),
        chrono::Local::now().format("%Y-%m-%d").to_string(),
    );
    vars.insert("app".to_string(), app.to_string());
    if let Some(ctx) = project_context(db) {
        vars.insert("project_name".to_string(), ctx.name.clone());
        if let Some(dir) = &ctx.dir {
            vars.insert("project_dir".to_string(), dir.clone());
        }
        vars.extend(global_variables(db));
        vars.extend(ctx.variables);
    } else {
        vars.extend(global_variables(db));
    }
    vars
}

/// Render `template` for `app` or fail with the coded error.
pub fn render(db: &Database, app: &str, template: &str) -> Result<String, AppError> {
    render_with(template, &variables_for(db, app)).map_err(|names| unknown_error(&names))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn renders_values_defaults_and_escapes() {
        let v = vars(&[("team", "Core"), ("lang", "Rust")]);
        assert_eq!(
            render_with("{{team}} writes {{ lang }}; tz={{tz|UTC}}; \\{{raw}}", &v).unwrap(),
            "Core writes Rust; tz=UTC; {{raw}}"
        );
        // Not placeholders: JSON-ish braces and invalid names stay.
        assert_eq!(
            render_with("{{ 1 }} {{a b}} {{", &v).unwrap(),
            "{{ 1 }} {{a b}} {{"
        );
    }

    #[test]
    fn unknown_variables_are_named() {
        let err = render_with("{{a}} {{b}} {{a}} {{c|x}}", &vars(&[])).unwrap_err();
        assert_eq!(err, vec!["a".to_string(), "b".to_string()]);
        let app_err = unknown_error(&err);
        assert_eq!(app_err.code(), "prompt.unknown_variables");
        assert!(app_err.to_string().contains("a, b"));
    }

    #[test]
    fn project_values_win_over_global_and_builtins() {
        let db = Database::memory().unwrap();
        set_global_variables(&db, &vars(&[("team", "Global"), ("tone", "calm")])).unwrap();
        assert_eq!(
            render(&db, "codex", "{{team}} {{app}}").unwrap(),
            "Global codex"
        );
        assert!(render(&db, "claude", "{{project_name}}").is_err());
        set_project_context(
            &db,
            &ProjectContext {
                name: "Shop".into(),
                dir: Some("/src/shop".into()),
                variables: vars(&[("team", "Payments")]),
            },
        )
        .unwrap();
        assert_eq!(
            render(
                &db,
                "claude",
                "{{team}}/{{tone}}/{{project_name}}/{{project_dir}}"
            )
            .unwrap(),
            "Payments/calm/Shop//src/shop"
        );
        assert!(set_global_variables(&db, &vars(&[("bad name", "x")])).is_err());
    }
}
