//! Render a library item into each app's file format (AG-06, AG-07).
//!
//! The library stores Claude Code's format (Markdown with optional YAML
//! front matter, `$ARGUMENTS` for command arguments). Other apps get:
//!
//! | Kind | App | File | Changes |
//! |---|---|---|---|
//! | agent | Claude Code | `~/.claude/agents/<name>.md` | none |
//! | agent | OpenCode | `~/.config/opencode/agents/<name>.md` | drops `name`, scalar `tools` (Claude's comma list), `color` and a `model` without a provider prefix; adds `mode: subagent` |
//! | command | Claude Code | `~/.claude/commands/<name>.md` | none |
//! | command | Codex | `~/.codex/prompts/<name>.md` | drops Claude-only keys (`allowed-tools`, `model`, `disable-model-invocation`) |
//! | command | Gemini CLI | `~/.gemini/commands/<name>.toml` | `description` + `prompt`, `$ARGUMENTS` → `{{args}}` |
//!
//! Front matter is handled line by line: kept lines are copied verbatim, so
//! a file already in the target format renders to itself.

use crate::app_config::AppType;
use crate::database::dao::library::LibraryKind;
use crate::error::AppError;

/// Front matter split into keyed blocks (a key line plus its indented
/// continuation lines), and the body after the closing `---`.
pub struct Document<'a> {
    pub front: Option<Vec<(String, Vec<&'a str>)>>,
    pub body: &'a str,
}

pub fn parse(content: &str) -> Document<'_> {
    let rest = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"));
    let Some(rest) = rest else {
        return Document {
            front: None,
            body: content,
        };
    };
    let mut blocks: Vec<(String, Vec<&str>)> = Vec::new();
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed == "---" {
            return Document {
                front: Some(blocks),
                body: &rest[offset..],
            };
        }
        let continuation = line.starts_with([' ', '\t']) || trimmed.is_empty();
        match (continuation, blocks.last_mut()) {
            (true, Some((_, lines))) => lines.push(line),
            _ => {
                let key = trimmed
                    .split_once(':')
                    .map(|(k, _)| k.trim().to_string())
                    .unwrap_or_default();
                blocks.push((key, vec![line]));
            }
        }
    }
    // No closing marker: not front matter.
    Document {
        front: None,
        body: content,
    }
}

/// Scalar value of a front-matter key (quotes removed), if inline.
pub fn value(doc: &Document<'_>, key: &str) -> Option<String> {
    let (_, lines) = doc.front.as_ref()?.iter().find(|(k, _)| k == key)?;
    let first = lines.first()?;
    let v = first.split_once(':')?.1.trim();
    if v.is_empty() {
        return None;
    }
    let v = v
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(v);
    Some(v.to_string())
}

fn is_scalar(lines: &[&str]) -> bool {
    lines
        .first()
        .and_then(|l| l.split_once(':'))
        .is_some_and(|(_, v)| !v.trim().is_empty())
}

fn rebuild(doc: &Document<'_>, keep: impl Fn(&str, &[&str]) -> bool, extra: &[String]) -> String {
    let mut out = String::from("---\n");
    if let Some(front) = &doc.front {
        for (key, lines) in front {
            if keep(key, lines) {
                for l in lines {
                    out.push_str(l);
                }
            }
        }
    }
    for line in extra {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("---\n");
    out.push_str(doc.body);
    out
}

fn has_key(doc: &Document<'_>, key: &str) -> bool {
    doc.front
        .as_ref()
        .is_some_and(|f| f.iter().any(|(k, _)| k == key))
}

/// OpenCode subagent file for a (Claude-format) agent.
fn opencode_agent(name: &str, content: &str) -> String {
    let doc = parse(content);
    let mut extra = Vec::new();
    if !has_key(&doc, "description") {
        extra.push(format!("description: {}", yaml_quote(name)));
    }
    if !has_key(&doc, "mode") {
        extra.push("mode: subagent".to_string());
    }
    rebuild(
        &doc,
        |key, lines| match key {
            "name" | "color" => false,
            // Claude's `tools: Read, Grep` list; OpenCode uses a map.
            "tools" => !is_scalar(lines),
            // Claude aliases (`sonnet`) mean nothing to OpenCode.
            "model" => lines.first().is_some_and(|l| l.contains('/')),
            _ => true,
        },
        &extra,
    )
}

/// Codex custom prompt: the same Markdown minus Claude-only keys.
fn codex_prompt(content: &str) -> String {
    let doc = parse(content);
    if doc.front.is_none() {
        return content.to_string();
    }
    rebuild(
        &doc,
        |key, _| !matches!(key, "allowed-tools" | "model" | "disable-model-invocation"),
        &[],
    )
}

fn yaml_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn toml_basic(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_multiline(s: &str) -> String {
    // Multi-line basic string; escape backslashes and any `"""` run (up to
    // two quotes may touch the closing delimiter). The newline after the
    // opening delimiter is not part of the value.
    let escaped = s.replace('\\', "\\\\").replace("\"\"\"", "\"\"\\\"");
    format!("\"\"\"\n{escaped}\"\"\"")
}

/// Gemini CLI custom command (TOML).
fn gemini_command(content: &str) -> Result<String, AppError> {
    let doc = parse(content);
    let prompt = doc.body.replace("$ARGUMENTS", "{{args}}");
    let mut out = String::new();
    if let Some(desc) = value(&doc, "description") {
        out.push_str(&format!("description = {}\n", toml_basic(&desc)));
    }
    out.push_str(&format!("prompt = {}\n", toml_multiline(&prompt)));
    // The file must read back as exactly this prompt.
    let parsed: toml::Table = toml::from_str(&out)
        .map_err(|e| AppError::Message(format!("invalid Gemini command TOML: {e}")))?;
    if parsed.get("prompt").and_then(|v| v.as_str()) != Some(prompt.as_str()) {
        return Err(AppError::Message(
            "Gemini command prompt did not round-trip".into(),
        ));
    }
    Ok(out)
}

/// Gemini TOML → library Markdown (for import).
pub fn markdown_from_gemini(toml_text: &str) -> Result<String, AppError> {
    let parsed: toml::Table = toml::from_str(toml_text)
        .map_err(|e| AppError::InvalidInput(format!("invalid Gemini command: {e}")))?;
    let prompt = parsed
        .get("prompt")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::InvalidInput("Gemini command has no prompt".into()))?
        .replace("{{args}}", "$ARGUMENTS");
    Ok(match parsed.get("description").and_then(|v| v.as_str()) {
        Some(d) => format!("---\ndescription: {}\n---\n{prompt}", yaml_quote(d)),
        None => prompt,
    })
}

/// File name (with extension) of an item in `app`'s folder.
pub fn file_name(kind: LibraryKind, app: &AppType, name: &str) -> String {
    match (kind, app) {
        (LibraryKind::Command, AppType::Gemini) => format!("{name}.toml"),
        _ => format!("{name}.md"),
    }
}

/// The file contents of `content` for `app`.
pub fn render(
    kind: LibraryKind,
    app: &AppType,
    name: &str,
    content: &str,
) -> Result<String, AppError> {
    match (kind, app) {
        (LibraryKind::Agent, AppType::Claude) | (LibraryKind::Command, AppType::Claude) => {
            Ok(content.to_string())
        }
        (LibraryKind::Agent, AppType::OpenCode) => Ok(opencode_agent(name, content)),
        (LibraryKind::Command, AppType::Codex) => Ok(codex_prompt(content)),
        (LibraryKind::Command, AppType::Gemini) => gemini_command(content),
        _ => Err(AppError::InvalidInput(format!(
            "{} cannot use library {}s",
            app.as_str(),
            kind.as_str()
        ))),
    }
}

/// Description shown in the list (front matter `description`).
pub fn description(content: &str) -> Option<String> {
    value(&parse(content), "description")
}
