//! MCP context cost (OB-11): how many tokens the tool definitions of an MCP
//! server add to every request of the apps it is enabled for.
//!
//! The health check (`services/mcp_health.rs`) keeps each tool's name,
//! description and input schema from `tools/list`. The definition the model
//! sees is roughly the Anthropic tool shape
//! `{"name": …, "description": …, "input_schema": …}` (compact JSON), so that
//! is what [`estimate_tokens`] counts.
//!
//! The estimate is a BPE-like heuristic, not a tokenizer: text is split into
//! runs of letters (camelCase and digits split further), digits, punctuation
//! and CJK characters, and each run is charged what a modern BPE vocabulary
//! typically spends on it. Against reference tokenizers (`cl100k_base` and
//! Anthropic's published tokenizer) it stays within 10% on real tool lists;
//! `fixtures_match_reference_tokenizers` checks the fixtures in
//! `mcp_context_fixtures/` (reference counts in `references.json`).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Letter runs up to this length are usually one token.
const ONE_TOKEN_WORD: usize = 12;
/// Characters per token for longer letter runs.
const LONG_WORD_CHARS: usize = 5;
/// Characters per token for punctuation runs (`":"`, `","`, `"},{"`).
const PUNCT_CHARS: usize = 4;
/// Tokens per CJK / kana / hangul character (×10).
const CJK_TOKENS_X10: u64 = 12;
/// Characters per token for digit runs.
const DIGIT_CHARS: usize = 3;

/// One tool of an MCP server, as listed by `tools/list`.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    #[cfg_attr(test, ts(type = "unknown"))]
    pub input_schema: Value,
    /// Estimated tokens of this definition.
    #[serde(default)]
    #[cfg_attr(test, ts(type = "number"))]
    pub tokens: u64,
}

impl McpToolDef {
    /// Build from one entry of a `tools/list` result.
    pub fn from_listing(tool: &Value) -> Option<Self> {
        let name = tool.get("name")?.as_str()?.to_string();
        let mut def = Self {
            name,
            description: tool
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string),
            input_schema: tool.get("inputSchema").cloned().unwrap_or(Value::Null),
            tokens: 0,
        };
        def.tokens = estimate_tokens(&definition_text(&def));
        Some(def)
    }
}

/// The compact JSON the model sees for `tool`.
pub fn definition_text(tool: &McpToolDef) -> String {
    let schema = if tool.input_schema.is_null() {
        json!({})
    } else {
        tool.input_schema.clone()
    };
    json!({
        "name": tool.name,
        "description": tool.description.as_deref().unwrap_or(""),
        "input_schema": schema,
    })
    .to_string()
}

/// Sum of the tools' estimates.
pub fn total_tokens(tools: &[McpToolDef]) -> u64 {
    tools.iter().map(|t| t.tokens).sum()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Letter,
    Digit,
    Space,
    Punct,
    Cjk,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x30FF   // CJK punctuation, hiragana, katakana
        | 0x3400..=0x9FFF // CJK ideographs
        | 0xAC00..=0xD7AF // hangul syllables
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF) // full-width forms
}

fn class(c: char) -> Class {
    if c.is_ascii() {
        if c.is_ascii_alphabetic() {
            Class::Letter
        } else if c.is_ascii_digit() {
            Class::Digit
        } else if c.is_ascii_whitespace() {
            Class::Space
        } else {
            Class::Punct
        }
    } else if is_cjk(c) {
        Class::Cjk
    } else if c.is_alphabetic() {
        Class::Letter
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Punct
    }
}

/// Tokens of a run of letters: camelCase humps are separate pieces.
fn word_tokens(word: &[char]) -> u64 {
    let mut tokens = 0u64;
    let mut piece_len = 0usize;
    let mut flush = |len: usize, tokens: &mut u64| {
        if len > 0 {
            *tokens += if len <= ONE_TOKEN_WORD {
                1
            } else {
                len.div_ceil(LONG_WORD_CHARS) as u64
            };
        }
    };
    for (i, c) in word.iter().enumerate() {
        // A new piece starts at an uppercase letter that follows a lowercase
        // one, or that starts a capitalised word after an acronym (`JSONData`).
        let boundary = i > 0
            && c.is_uppercase()
            && (word[i - 1].is_lowercase()
                || word.get(i + 1).is_some_and(|n| n.is_lowercase()) && word[i - 1].is_uppercase());
        if boundary {
            flush(piece_len, &mut tokens);
            piece_len = 0;
        }
        piece_len += 1;
    }
    flush(piece_len, &mut tokens);
    tokens
}

/// Estimated number of tokens of `text`.
pub fn estimate_tokens(text: &str) -> u64 {
    let chars: Vec<char> = text.chars().collect();
    let mut x10 = 0u64;
    let mut i = 0;
    while i < chars.len() {
        let kind = class(chars[i]);
        let mut j = i + 1;
        while j < chars.len() && class(chars[j]) == kind {
            j += 1;
        }
        let run = &chars[i..j];
        x10 += match kind {
            Class::Letter => word_tokens(run) * 10,
            Class::Digit => run.len().div_ceil(DIGIT_CHARS) as u64 * 10,
            Class::Punct => run.len().div_ceil(PUNCT_CHARS) as u64 * 10,
            Class::Cjk => run.len() as u64 * CJK_TOKENS_X10,
            // A single space belongs to the next word.
            Class::Space => u64::from(run.len() > 1) * 10,
        };
        i = j;
    }
    x10.div_ceil(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: [(&str, &str); 5] = [
        (
            "browser.json",
            include_str!("mcp_context_fixtures/browser.json"),
        ),
        (
            "database.json",
            include_str!("mcp_context_fixtures/database.json"),
        ),
        (
            "filesystem.json",
            include_str!("mcp_context_fixtures/filesystem.json"),
        ),
        (
            "github.json",
            include_str!("mcp_context_fixtures/github.json"),
        ),
        (
            "memory_cjk.json",
            include_str!("mcp_context_fixtures/memory_cjk.json"),
        ),
    ];

    fn tools(fixture: &str) -> Vec<McpToolDef> {
        let doc: Value = serde_json::from_str(fixture).unwrap();
        doc["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(McpToolDef::from_listing)
            .collect()
    }

    /// OB-11 acceptance: within 10% of reference tokenizers on fixture tool
    /// lists (the counts in `references.json` were produced by
    /// `js-tiktoken` `cl100k_base` and `@anthropic-ai/tokenizer` on the same
    /// compact JSON, see the file's `generatedBy`).
    #[test]
    fn fixtures_match_reference_tokenizers() {
        let refs: Value =
            serde_json::from_str(include_str!("mcp_context_fixtures/references.json")).unwrap();
        for (name, fixture) in FIXTURES {
            let estimate = total_tokens(&tools(fixture)) as f64;
            for tokenizer in ["cl100k_base", "anthropic"] {
                let reference = refs["fixtures"][name][tokenizer].as_f64().unwrap();
                let error = (estimate - reference).abs() / reference;
                assert!(
                    error <= 0.10,
                    "{name}: estimate {estimate} vs {tokenizer} {reference} ({:.1}%)",
                    error * 100.0
                );
            }
        }
    }

    #[test]
    fn definition_text_is_the_anthropic_tool_shape() {
        let def = McpToolDef::from_listing(&json!({
            "name": "t", "description": "d", "inputSchema": {"type": "object"},
            "annotations": {"title": "ignored"}
        }))
        .unwrap();
        assert_eq!(
            definition_text(&def),
            r#"{"name":"t","description":"d","input_schema":{"type":"object"}}"#
        );
        assert!(def.tokens > 0);
        let bare = McpToolDef::from_listing(&json!({"name": "x"})).unwrap();
        assert_eq!(
            definition_text(&bare),
            r#"{"name":"x","description":"","input_schema":{}}"#
        );
        assert!(McpToolDef::from_listing(&json!({"description": "no name"})).is_none());
    }

    #[test]
    fn word_and_run_rules() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("hello"), 1);
        assert_eq!(estimate_tokens("hello world"), 2);
        // camelCase humps and acronyms split.
        assert_eq!(estimate_tokens("excludePatterns"), 2);
        assert_eq!(estimate_tokens("JSONData"), 2);
        assert_eq!(estimate_tokens("1234567"), 3);
        assert_eq!(estimate_tokens("\":\""), 1);
        assert_eq!(estimate_tokens("知识图谱"), 5);
        assert!(estimate_tokens(&"a".repeat(100)) >= 20);
    }
}
