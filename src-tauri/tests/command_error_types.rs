//! REF-01: every Tauri command returns `AppError` (serialised as `{ code, message }`),
//! never a bare `String` error. This is the CI guard against new string errors.

#[test]
fn no_command_returns_a_string_error() {
    let mut offenders = Vec::new();
    let mut stack = vec![std::path::PathBuf::from("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let mut rest = text.as_str();
            while let Some(i) = rest.find("#[tauri::command") {
                rest = &rest[i + 1..];
                let Some(fn_at) = rest.find("fn ") else { break };
                let Some(brace) = rest[fn_at..].find('{') else {
                    break;
                };
                let sig = rest[fn_at..fn_at + brace].trim_end();
                let compact: String = sig.split_whitespace().collect::<Vec<_>>().join(" ");
                if compact.ends_with(", String>") {
                    let name = compact.split('(').next().unwrap_or("").to_string();
                    offenders.push(format!("{}: {name}", path.display()));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "commands must return AppError, not String: {offenders:#?}"
    );
}
