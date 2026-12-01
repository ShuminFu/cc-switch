//! QA-04: commands report user-facing errors as coded `AppError`s (the UI
//! translates `backendErrors.<code>`), so no Chinese text may be built into
//! an error under `commands/`. This scans the non-test sources for string
//! literals with CJK characters outside log macros, which only log text
//! (`log::warn!`, …) may still contain.

use std::path::Path;

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{ff00}'..='\u{ffef}')
}

/// Drop `#[cfg(test)] mod …` blocks and `//` comments, keeping offsets of
/// the remaining code meaningful enough for line numbers.
fn production_code(src: &str) -> String {
    let src = match src.find("#[cfg(test)]\nmod ") {
        Some(pos) => &src[..pos],
        None => src,
    };
    src.lines()
        .map(|line| {
            // Cut a `//` comment that is not inside a string literal.
            let mut in_str = false;
            let mut prev = '\0';
            for (i, c) in line.char_indices() {
                match c {
                    '"' if prev != '\\' => in_str = !in_str,
                    '/' if !in_str && prev == '/' => return &line[..i - 1],
                    _ => {}
                }
                prev = if prev == '\\' && c == '\\' { '\0' } else { c };
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The macro or function whose argument list contains byte offset `pos`.
fn enclosing_call(code: &str, pos: usize) -> &str {
    let mut depth = 0i32;
    for (i, c) in code[..pos].char_indices().rev() {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth > 0 => depth -= 1,
            '(' => {
                let before = code[..i].trim_end();
                let start = before
                    .rfind(|ch: char| {
                        !(ch.is_alphanumeric() || ch == '_' || ch == ':' || ch == '!')
                    })
                    .map_or(0, |s| s + 1);
                return &before[start..];
            }
            '{' | '[' => return "",
            _ => {}
        }
    }
    ""
}

fn is_log_macro(call: &str) -> bool {
    let name = call.trim_start_matches("log::");
    matches!(
        name,
        "trace!" | "debug!" | "info!" | "warn!" | "error!" | "println!" | "eprintln!"
    )
}

/// `(file:line, literal)` of every CJK string literal outside log macros.
fn cjk_literals(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).expect("read commands dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            cjk_literals(&path, out);
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.ends_with(".rs") || name.ends_with("tests.rs") {
            continue;
        }
        let code = production_code(&std::fs::read_to_string(&path).expect("read source"));
        let mut start = None;
        let mut prev = '\0';
        for (i, c) in code.char_indices() {
            if c == '"' && prev != '\\' && prev != '\'' {
                match start.take() {
                    None => start = Some(i),
                    Some(s) => {
                        let lit = &code[s + 1..i];
                        if lit.chars().any(is_cjk) && !is_log_macro(enclosing_call(&code, s)) {
                            let line = code[..s].matches('\n').count() + 1;
                            out.push((format!("{}:{line}", path.display()), lit.to_string()));
                        }
                    }
                }
            }
            prev = if prev == '\\' && c == '\\' { '\0' } else { c };
        }
    }
}

#[test]
fn commands_build_no_chinese_error_text() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut found = Vec::new();
    cjk_literals(&dir, &mut found);
    assert!(
        found.is_empty(),
        "CJK text outside log macros in commands/ (use AppError::coded / failed / not_found \
         and a `backendErrors` key in every locale, see docs/dev/error-codes.md):\n{}",
        found
            .iter()
            .map(|(at, lit)| format!("  {at}: \"{lit}\""))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn scanner_flags_error_text_but_not_logs() {
    let code = production_code(
        "fn a() {\n    log::warn!(\n        \"日志 {}\",\n        x\n    );\n    \
         Err(format!(\"错误: {e}\"))\n}\n// \"注释\"\n",
    );
    let log_pos = code.find("\"日志").unwrap();
    let err_pos = code.find("\"错误").unwrap();
    assert!(is_log_macro(enclosing_call(&code, log_pos)));
    assert_eq!(enclosing_call(&code, err_pos), "format!");
    assert!(!code.contains("注释"));
}

/// Every `AppError::coded` / `failed` / `not_found` call names a code (and
/// action / kind) with a `backendErrors` entry in every locale.
#[test]
fn coded_errors_have_translations_in_every_locale() {
    fn sources(dir: &Path, out: &mut String) {
        for entry in std::fs::read_dir(dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("read source"));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut src = String::new();
    sources(&root.join("src"), &mut src);
    let mut keys = std::collections::BTreeSet::new();
    for (call, prefix) in [
        ("AppError::coded(", ""),
        ("Self::coded(", ""),
        ("AppError::failed(", "actions."),
        ("AppError::not_found(", "kinds."),
    ] {
        for (pos, _) in src.match_indices(call) {
            let rest = src[pos + call.len()..].trim_start();
            let Some(lit) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) else {
                continue;
            };
            let is_code = !lit.is_empty()
                && lit
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
            if is_code {
                keys.insert(format!("{prefix}{lit}"));
            }
        }
    }
    keys.insert("OPERATION_FAILED".into());
    keys.insert("NOT_FOUND".into());
    assert!(keys.len() > 20, "found only {keys:?}");
    let locales = root.join("../src/i18n/locales");
    for entry in std::fs::read_dir(&locales).expect("read locales") {
        let path = entry.expect("locale").path();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read locale"))
                .expect("locale json");
        for key in &keys {
            let mut node = &json["backendErrors"];
            for part in key.split('.') {
                node = &node[part];
            }
            assert!(
                node.as_str().is_some_and(|t| !t.is_empty()),
                "{}: missing backendErrors.{key}",
                path.display()
            );
        }
    }
}
