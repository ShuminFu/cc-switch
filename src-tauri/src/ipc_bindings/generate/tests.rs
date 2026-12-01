//! Consistency checks for the generated command bindings (NX-05).

use super::{camel, commands, object_commands::object_commands, registered_commands};
use std::collections::BTreeSet;
use std::path::Path;

fn rust_sources(dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(std::fs::read_to_string(&path).expect("read source"));
        }
    }
}

/// Split on `sep` outside `<>`, `()`, `[]` and `{}`.
fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for ch in s.chars() {
        match ch {
            '<' | '(' | '[' | '{' => depth += 1,
            '>' | ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if ch == sep && depth == 0 {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    out.push(cur);
    out.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

/// Arguments the frontend passes to the `#[tauri::command]` named `name`, as
/// Tauri expects them (camelCase unless `rename_all = "snake_case"`), with a
/// `?` suffix for `Option<_>` arguments. Injected arguments (state, app
/// handle, window) are skipped.
fn rust_command_args(sources: &[String], name: &str) -> Option<Vec<String>> {
    for src in sources {
        let (plain, generic) = (format!("fn {name}("), format!("fn {name}<"));
        let starts = src
            .match_indices(plain.as_str())
            .chain(src.match_indices(generic.as_str()));
        for (pos, _) in starts {
            let before = &src[..pos];
            let Some(attr_pos) = before.rfind("#[tauri::command") else {
                continue;
            };
            // The attribute must belong to this fn (no other item in between).
            if before[attr_pos..].contains('}') || before[attr_pos..].contains(';') {
                continue;
            }
            let snake = before[attr_pos..]
                .lines()
                .next()
                .is_some_and(|l| l.contains("snake_case"));
            // Skip generic parameters (`fn open_file_dialog<R: Runtime>(`).
            let open = pos + src[pos..].find('(').expect("parameter list");
            let mut depth = 0;
            let mut close = open;
            for (i, ch) in src[open..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    close = open + i;
                    break;
                }
            }
            let params: String = src[open + 1..close]
                .lines()
                .map(|l| l.split("//").next().unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n");
            let mut args = Vec::new();
            for param in split_top_level(&params, ',') {
                // Drop parameter attributes like `#[allow(non_snake_case)]`.
                let mut param = param.trim().to_string();
                while param.starts_with("#[") {
                    let end = param.find(']').expect("attribute end");
                    param = param[end + 1..].trim().to_string();
                }
                let (pat, ty) = param.split_once(':').expect("param pattern");
                let ty: String = ty.split_whitespace().collect();
                if ["State<", "AppHandle", "Window", "Webview"]
                    .iter()
                    .any(|t| ty.contains(t))
                {
                    continue;
                }
                let pat = pat.trim().trim_start_matches("mut ").trim();
                // Tauri drops leading underscores (`_app` is sent as `app`).
                let pat = pat.trim_start_matches('_');
                let key = if snake { pat.to_string() } else { camel(pat) };
                let opt = if ty.starts_with("Option<") { "?" } else { "" };
                args.push(format!("{key}{opt}"));
            }
            return Some(args);
        }
    }
    None
}

fn sources() -> Vec<String> {
    let mut out = Vec::new();
    rust_sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    out
}

#[test]
fn registered_commands_include_camel_case_names() {
    let names = registered_commands();
    for n in ["queryProviderUsage", "testUsageScript", "get_providers"] {
        assert!(names.iter().any(|x| x == n), "{n} missing from {names:?}");
    }
    // Nothing from the `// …` comments inside generate_handler! leaks in.
    assert!(names.iter().all(|n| !n.contains(' ')));
}

#[test]
fn every_wrapper_names_a_registered_command_once() {
    let registered: BTreeSet<String> = registered_commands().into_iter().collect();
    let mut seen = BTreeSet::new();
    let names = commands()
        .iter()
        .map(|c| c.name)
        .chain(object_commands().iter().map(|c| c.name))
        .collect::<Vec<_>>();
    for name in names {
        assert!(registered.contains(name), "{name} is not registered");
        assert!(seen.insert(name), "{name} has two wrappers");
    }
}

#[test]
fn object_command_args_match_rust_signatures() {
    let sources = sources();
    for c in object_commands() {
        let rust = rust_command_args(&sources, c.name)
            .unwrap_or_else(|| panic!("no #[tauri::command] fn {}", c.name));
        let table: Vec<String> = c.args.iter().map(|(n, _)| n.to_string()).collect();
        assert_eq!(table, rust, "arguments of {}", c.name);
    }
}

#[test]
fn positional_command_args_match_rust_signatures() {
    let sources = sources();
    for c in commands() {
        let rust = rust_command_args(&sources, c.name)
            .unwrap_or_else(|| panic!("no #[tauri::command] fn {}", c.name));
        let strip = |n: &str| n.trim_end_matches('?').to_string();
        // The payload is an object, so only the set of names matters here.
        let table: BTreeSet<String> = c.args.iter().map(|(n, _)| strip(n)).collect();
        let rust: BTreeSet<String> = rust.iter().map(|n| strip(n)).collect();
        assert_eq!(table, rust, "arguments of {}", c.name);
    }
}

#[test]
fn object_wrappers_render_typed_arguments() {
    let rendered = super::render();
    assert!(rendered.contains(
        "  queryProviderUsage: (args: { providerId: string; app: string }) => invoke<UsageResult>(\"queryProviderUsage\", args),"
    ));
}

/// CA-09: every wrapper returns a concrete type. A command whose return is
/// not generated must not fall back to `unknown` / a caller-chosen type
/// argument; arbitrary JSON is allowed only for the commands listed (with the
/// reason) in `JSON_VALUE_COMMANDS`.
#[test]
fn wrappers_have_concrete_return_types() {
    use super::object_commands::{JSON_VALUE, JSON_VALUE_COMMANDS};
    let rendered = super::render();
    assert!(!rendered.contains("<R = unknown>"), "generic wrapper left");
    assert!(
        !rendered.contains("invoke<unknown>"),
        "wrapper returns unknown"
    );
    let allowed: BTreeSet<&str> = JSON_VALUE_COMMANDS.iter().map(|(n, _)| *n).collect();
    let returning_json: BTreeSet<&str> = object_commands()
        .iter()
        .filter(|c| {
            c.ret
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|w| w == JSON_VALUE)
        })
        .map(|c| c.name)
        .collect();
    assert_eq!(
        returning_json, allowed,
        "commands returning JsonValue must be listed, with the reason, in JSON_VALUE_COMMANDS"
    );
    assert!(JSON_VALUE_COMMANDS.iter().all(|(_, why)| !why.is_empty()));
    // Positional wrappers must not return `unknown` either.
    assert!(commands().iter().all(|c| c.ret != "unknown"));
}
