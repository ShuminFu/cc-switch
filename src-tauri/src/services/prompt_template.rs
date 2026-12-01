//! Prompt templates (PROMPT-F1).
//!
//! A prompt's content may use placeholders that are filled in when the prompt
//! is written to the app's prompt file (`CLAUDE.md`, `AGENTS.md`, …) or to a
//! project folder:
//!
//! ```text
//! {{project}}        name of the current project (profile) for this app, or empty
//! {{app}}            app id (claude, codex, …)
//! {{date}}           today's date, YYYY-MM-DD (local time)
//! {{include:NAME}}   another prompt of the same app, by id or name (nested up to 5 levels)
//! ```
//!
//! Anything else in `{{…}}` is left as written, so existing prompts that
//! contain braces are unchanged; content without `{{` is returned as is.

use indexmap::IndexMap;

use crate::prompt::Prompt;

const MAX_INCLUDE_DEPTH: usize = 5;

/// Values available to a template.
#[derive(Debug, Clone, Default)]
pub struct TemplateContext {
    pub project: Option<String>,
    pub app: String,
    pub date: String,
}

impl TemplateContext {
    pub fn new(app: &str, project: Option<String>) -> Self {
        Self {
            project,
            app: app.to_string(),
            date: chrono::Local::now().format("%Y-%m-%d").to_string(),
        }
    }
}

/// Whether `content` uses any placeholder this module fills in.
pub fn is_template(content: &str) -> bool {
    content.contains("{{")
}

/// Render `content` with `ctx`; `prompts` are the app's prompts for includes.
pub fn render(content: &str, prompts: &IndexMap<String, Prompt>, ctx: &TemplateContext) -> String {
    let mut stack = Vec::new();
    render_inner(content, prompts, ctx, &mut stack)
}

fn find_include<'a>(prompts: &'a IndexMap<String, Prompt>, key: &str) -> Option<&'a Prompt> {
    prompts
        .get(key)
        .or_else(|| prompts.values().find(|p| p.name.trim() == key))
}

fn render_inner(
    content: &str,
    prompts: &IndexMap<String, Prompt>,
    ctx: &TemplateContext,
    stack: &mut Vec<String>,
) -> String {
    if !is_template(content) {
        return content.to_string();
    }
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let raw = &after[..end];
        let token = raw.trim();
        let replacement: Option<String> = match token {
            "project" => Some(ctx.project.clone().unwrap_or_default()),
            "app" => Some(ctx.app.clone()),
            "date" => Some(ctx.date.clone()),
            t => t.strip_prefix("include:").and_then(|key| {
                let key = key.trim();
                let prompt = find_include(prompts, key)?;
                if stack.len() >= MAX_INCLUDE_DEPTH || stack.contains(&prompt.id) {
                    // cycle or too deep: leave the placeholder in place
                    return None;
                }
                stack.push(prompt.id.clone());
                let text = render_inner(&prompt.content, prompts, ctx, stack);
                stack.pop();
                Some(text.trim_end_matches('\n').to_string())
            }),
        };
        match replacement {
            Some(r) => out.push_str(&r),
            None => {
                out.push_str("{{");
                out.push_str(raw);
                out.push_str("}}");
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(id: &str, name: &str, content: &str) -> Prompt {
        Prompt {
            id: id.into(),
            name: name.into(),
            content: content.into(),
            description: None,
            enabled: false,
            created_at: None,
            updated_at: None,
        }
    }

    fn ctx() -> TemplateContext {
        TemplateContext {
            project: Some("Acme".into()),
            app: "claude".into(),
            date: "2026-12-01".into(),
        }
    }

    #[test]
    fn plain_content_is_unchanged() {
        let p = IndexMap::new();
        for s in ["# Rules\nbe nice", "a { b } c", "{single}", "unclosed {{ x"] {
            assert_eq!(render(s, &p, &ctx()), s);
        }
    }

    #[test]
    fn variables_are_filled_and_unknown_ones_kept() {
        let p = IndexMap::new();
        assert_eq!(
            render(
                "Project {{project}} on {{ app }} ({{date}}) {{other}}",
                &p,
                &ctx()
            ),
            "Project Acme on claude (2026-12-01) {{other}}"
        );
        let no_project = TemplateContext {
            project: None,
            ..ctx()
        };
        assert_eq!(render("[{{project}}]", &p, &no_project), "[]");
    }

    #[test]
    fn includes_compose_snippets_by_id_or_name() {
        let mut p = IndexMap::new();
        p.insert(
            "style".into(),
            prompt("style", "Style guide", "Use tabs.\n"),
        );
        p.insert(
            "base".into(),
            prompt(
                "base",
                "Base",
                "Base for {{project}}\n{{include:Style guide}}",
            ),
        );
        let out = render("{{include:base}}\n\nExtra {{include:missing}}", &p, &ctx());
        assert_eq!(out, "Base for Acme\nUse tabs.\n\nExtra {{include:missing}}");
    }

    #[test]
    fn include_cycles_stop() {
        let mut p = IndexMap::new();
        p.insert("a".into(), prompt("a", "A", "A>{{include:b}}"));
        p.insert("b".into(), prompt("b", "B", "B>{{include:a}}"));
        assert_eq!(render("{{include:a}}", &p, &ctx()), "A>B>{{include:a}}");
    }
}
