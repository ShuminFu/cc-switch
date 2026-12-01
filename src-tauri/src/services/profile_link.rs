//! Project profiles outside the app (FEAT-09): JSON export/import, activation
//! by name, `.cc-switch.toml` discovery and shell hooks.
//!
//! Design: `docs/dev/specs/profile-auto-activation.md`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::profile::{ProfilePayload, ProfileScope, ProfileService};
use crate::database::Profile;
use crate::error::AppError;
use crate::store::AppState;

pub const EXPORT_FORMAT: &str = "cc-switch-profile";
pub const EXPORT_VERSION: u32 = 1;
pub const PROJECT_FILE: &str = ".cc-switch.toml";

/// Portable profile document (no database ids).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileExport {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub payload: ProfilePayload,
}

pub fn export_profile(state: &AppState, id: &str) -> Result<String, AppError> {
    let profile = state
        .db
        .get_profile(id)?
        .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {id}")))?;
    let payload: ProfilePayload = serde_json::from_str(&profile.payload)
        .map_err(|e| AppError::Config(format!("invalid profile payload: {e}")))?;
    serde_json::to_string_pretty(&ProfileExport {
        format: EXPORT_FORMAT.into(),
        version: EXPORT_VERSION,
        name: profile.name,
        payload,
    })
    .map_err(|e| AppError::JsonSerialize { source: e })
}

/// Parse and validate an exported profile document.
pub fn parse_export(json: &str) -> Result<ProfileExport, AppError> {
    let doc: ProfileExport = serde_json::from_str(json)
        .map_err(|e| AppError::InvalidInput(format!("not a CC Switch profile: {e}")))?;
    if doc.format != EXPORT_FORMAT {
        return Err(AppError::InvalidInput(format!(
            "unexpected format '{}'",
            doc.format
        )));
    }
    if doc.version > EXPORT_VERSION {
        return Err(AppError::InvalidInput(format!(
            "profile export version {} is newer than supported ({EXPORT_VERSION})",
            doc.version
        )));
    }
    if doc.name.trim().is_empty() {
        return Err(AppError::InvalidInput("profile name is empty".into()));
    }
    Ok(doc)
}

/// Import an exported profile as a new profile. A name clash gets a numeric
/// suffix; nothing is applied.
pub fn import_profile(state: &AppState, json: &str) -> Result<Profile, AppError> {
    let doc = parse_export(json)?;
    let existing: Vec<String> = state
        .db
        .get_all_profiles()?
        .into_iter()
        .map(|p| p.name)
        .collect();
    let base = doc.name.trim().to_string();
    let mut name = base.clone();
    let mut n = 2;
    while existing.iter().any(|e| e == &name) {
        name = format!("{base} ({n})");
        n += 1;
    }
    let now = chrono::Utc::now().timestamp();
    let profile = Profile {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        payload: serde_json::to_string(&doc.payload)
            .map_err(|e| AppError::JsonSerialize { source: e })?,
        sort_order: None,
        created_at: Some(now),
        updated_at: Some(now),
    };
    state.db.save_profile(&profile)?;
    Ok(profile)
}

/// Find a profile by name (exact, then case-insensitive).
pub fn find_by_name(state: &AppState, name: &str) -> Result<Option<Profile>, AppError> {
    let all = state.db.get_all_profiles()?;
    let name = name.trim();
    Ok(all
        .iter()
        .find(|p| p.name == name)
        .or_else(|| all.iter().find(|p| p.name.eq_ignore_ascii_case(name)))
        .cloned())
}

/// Activate a profile by name for `scope` (what the shell hook asks for).
pub fn activate_by_name(
    state: &AppState,
    name: &str,
    scope: ProfileScope,
) -> Result<(String, Vec<String>), AppError> {
    let profile = find_by_name(state, name)?
        .ok_or_else(|| AppError::InvalidInput(format!("No project named '{name}'")))?;
    let (warnings, _) = ProfileService::apply(state, &profile.id, scope)?;
    Ok((profile.id, warnings))
}

/// Contents of a `.cc-switch.toml` project file.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ProjectFile {
    /// Profile name to activate in this directory tree (optional since a
    /// file may only pin providers, AG-01).
    #[serde(default)]
    pub profile: String,
    /// Profile scope; defaults to `claude`.
    #[serde(default)]
    pub scope: Option<String>,
    /// CA-13: prompt variables for this project (`[variables]`).
    #[serde(default)]
    pub variables: std::collections::BTreeMap<String, String>,
}

/// CA-13: the prompt-variable context of `profile_name` when `cwd` is inside
/// a project whose `.cc-switch.toml` names that profile.
pub fn project_context_for(
    cwd: &Path,
    profile_name: &str,
) -> Option<crate::services::prompt_vars::ProjectContext> {
    let (path, file) = find_project_file(cwd)?;
    if !file
        .profile
        .trim()
        .eq_ignore_ascii_case(profile_name.trim())
    {
        return None;
    }
    Some(crate::services::prompt_vars::ProjectContext {
        name: profile_name.to_string(),
        dir: path.parent().map(|d| d.display().to_string()),
        variables: file.variables,
    })
}

/// Walk up from `dir` to the nearest `.cc-switch.toml`.
pub fn find_project_file(dir: &Path) -> Option<(PathBuf, ProjectFile)> {
    for d in dir.ancestors() {
        let path = d.join(PROJECT_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            match toml::from_str::<ProjectFile>(&text) {
                Ok(file) if !file.profile.trim().is_empty() => return Some((path, file)),
                Ok(_) => return None,
                Err(e) => {
                    log::warn!("ignoring invalid {}: {e}", path.display());
                    return None;
                }
            }
        }
    }
    None
}

/// Shells a hook can be generated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookShell {
    Bash,
    Zsh,
    Fish,
    Pwsh,
}

impl HookShell {
    pub fn parse(s: &str) -> Result<Self, AppError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bash" => Ok(Self::Bash),
            "zsh" => Ok(Self::Zsh),
            "fish" => Ok(Self::Fish),
            "pwsh" | "powershell" => Ok(Self::Pwsh),
            other => Err(AppError::InvalidInput(format!(
                "unsupported shell: {other}"
            ))),
        }
    }
}

/// POSIX part shared by bash and zsh: find the project file, read
/// `profile`/`scope`, and open the activation deeplink when it changes.
/// `CC_SWITCH_OPEN` overrides the opener (used by tests).
const POSIX_CORE: &str = r#"
__cc_switch_find() {
  local d="$PWD"
  while [ -n "$d" ]; do
    if [ -f "$d/.cc-switch.toml" ]; then printf '%s\n' "$d/.cc-switch.toml"; return 0; fi
    [ "$d" = "/" ] && break
    d="${d%/*}"; [ -z "$d" ] && d="/"
  done
  return 1
}
__cc_switch_value() {
  sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*[\"']\([^\"']*\)[\"'].*/\1/p" "$2" | head -n 1
}
__cc_switch_urlencode() {
  local s="$1" out="" c i
  for (( i=0; i<${#s}; i++ )); do
    c="${s:$i:1}"
    case "$c" in
      [a-zA-Z0-9.~_-]) out+="$c" ;;
      *) out+=$(printf '%%%02X' "'$c") ;;
    esac
  done
  printf '%s' "$out"
}
__cc_switch_hook() {
  local file name scope key
  file="$(__cc_switch_find)" || return 0
  name="$(__cc_switch_value profile "$file")"
  [ -z "$name" ] && return 0
  scope="$(__cc_switch_value scope "$file")"
  [ -z "$scope" ] && scope="claude"
  key="$scope:$name"
  [ "$key" = "${CC_SWITCH_PROFILE:-}" ] && return 0
  export CC_SWITCH_PROFILE="$key"
  local url="ccswitch://v1/import?resource=profile&action=activate&scope=$(__cc_switch_urlencode "$scope")&name=$(__cc_switch_urlencode "$name")"
  local opener="${CC_SWITCH_OPEN:-}"
  if [ -z "$opener" ]; then
    if command -v open >/dev/null 2>&1 && [ "$(uname)" = "Darwin" ]; then opener="open";
    elif command -v xdg-open >/dev/null 2>&1; then opener="xdg-open";
    else return 0; fi
  fi
  "$opener" "$url" >/dev/null 2>&1 &
}
"#;

pub fn hook_script(shell: HookShell) -> String {
    let header = "# CC Switch project hook (FEAT-09): activates the project named in the\n# nearest .cc-switch.toml when you cd into it. The app asks before switching.\n";
    match shell {
        HookShell::Bash => format!(
            "{header}{POSIX_CORE}\ncase \";${{PROMPT_COMMAND:-}};\" in\n  *\";__cc_switch_hook;\"*) ;;\n  *) PROMPT_COMMAND=\"__cc_switch_hook${{PROMPT_COMMAND:+;$PROMPT_COMMAND}}\" ;;\nesac\n"
        ),
        HookShell::Zsh => format!(
            "{header}{POSIX_CORE}\nautoload -Uz add-zsh-hook\nadd-zsh-hook chpwd __cc_switch_hook\n__cc_switch_hook\n"
        ),
        HookShell::Fish => format!(
            r#"{header}
function __cc_switch_hook --on-variable PWD
    set -l d $PWD
    set -l file
    while test -n "$d"
        if test -f "$d/.cc-switch.toml"
            set file "$d/.cc-switch.toml"
            break
        end
        test "$d" = "/"; and break
        set d (dirname "$d")
    end
    test -z "$file"; and return
    set -l name (string match -r -g '^\s*profile\s*=\s*["\']([^"\']*)["\']' < $file)[1]
    test -z "$name"; and return
    set -l scope (string match -r -g '^\s*scope\s*=\s*["\']([^"\']*)["\']' < $file)[1]
    test -z "$scope"; and set scope claude
    set -l key "$scope:$name"
    test "$key" = "$CC_SWITCH_PROFILE"; and return
    set -gx CC_SWITCH_PROFILE $key
    set -l url "ccswitch://v1/import?resource=profile&action=activate&scope="(string escape --style=url $scope)"&name="(string escape --style=url $name)
    set -l opener $CC_SWITCH_OPEN
    if test -z "$opener"
        if test (uname) = Darwin; set opener open; else; set opener xdg-open; end
    end
    command -q $opener; and $opener $url >/dev/null 2>&1 &
end
__cc_switch_hook
"#
        ),
        HookShell::Pwsh => format!(
            r#"{header}
function global:__CcSwitchHook {{
    $d = (Get-Location).Path
    $file = $null
    while ($d) {{
        $candidate = Join-Path $d '.cc-switch.toml'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {{ $file = $candidate; break }}
        $parent = Split-Path -Parent $d
        if ($parent -eq $d) {{ break }}
        $d = $parent
    }}
    if (-not $file) {{ return }}
    $text = Get-Content -LiteralPath $file -Raw
    $name = if ($text -match '(?m)^\s*profile\s*=\s*["'']([^"'']*)["'']') {{ $Matches[1] }} else {{ '' }}
    if (-not $name) {{ return }}
    $scope = if ($text -match '(?m)^\s*scope\s*=\s*["'']([^"'']*)["'']') {{ $Matches[1] }} else {{ 'claude' }}
    $key = "${{scope}}:${{name}}"
    if ($env:CC_SWITCH_PROFILE -eq $key) {{ return }}
    $env:CC_SWITCH_PROFILE = $key
    $url = "ccswitch://v1/import?resource=profile&action=activate&scope=$([uri]::EscapeDataString($scope))&name=$([uri]::EscapeDataString($name))"
    if ($env:CC_SWITCH_OPEN) {{ & $env:CC_SWITCH_OPEN $url | Out-Null }} else {{ Start-Process $url | Out-Null }}
}}
$global:__CcSwitchPrompt = $function:prompt
function global:prompt {{ __CcSwitchHook; & $global:__CcSwitchPrompt }}
"#
        ),
    }
}

/// Deeplink tails of each hook, swapped out by [`hook_script_cli`].
const POSIX_DEEPLINK_TAIL: &str = r#"  local url="ccswitch://v1/import?resource=profile&action=activate&scope=$(__cc_switch_urlencode "$scope")&name=$(__cc_switch_urlencode "$name")"
  local opener="${CC_SWITCH_OPEN:-}"
  if [ -z "$opener" ]; then
    if command -v open >/dev/null 2>&1 && [ "$(uname)" = "Darwin" ]; then opener="open";
    elif command -v xdg-open >/dev/null 2>&1; then opener="xdg-open";
    else return 0; fi
  fi
  "$opener" "$url" >/dev/null 2>&1 &
"#;
const FISH_DEEPLINK_TAIL: &str = r#"    set -l url "ccswitch://v1/import?resource=profile&action=activate&scope="(string escape --style=url $scope)"&name="(string escape --style=url $name)
    set -l opener $CC_SWITCH_OPEN
    if test -z "$opener"
        if test (uname) = Darwin; set opener open; else; set opener xdg-open; end
    end
    command -q $opener; and $opener $url >/dev/null 2>&1 &
"#;
const PWSH_DEEPLINK_TAIL: &str = r#"    $url = "ccswitch://v1/import?resource=profile&action=activate&scope=$([uri]::EscapeDataString($scope))&name=$([uri]::EscapeDataString($name))"
    if ($env:CC_SWITCH_OPEN) { & $env:CC_SWITCH_OPEN $url | Out-Null } else { Start-Process $url | Out-Null }
"#;

/// PL-01: the same hook, but activating through the companion CLI
/// (`cc-switch-cli profile activate … --yes`) instead of a deeplink, so no
/// confirmation dialog opens. `program` is the CLI's path; `CC_SWITCH_CLI`
/// overrides it at run time.
pub fn hook_script_cli(shell: HookShell, program: &str) -> String {
    let script = hook_script(shell).replace(
        "The app asks before switching.",
        "Switches without asking (cc-switch-cli --yes).",
    );
    match shell {
        HookShell::Bash | HookShell::Zsh => {
            let quoted = format!("'{}'", program.replace('\'', r"'\''"));
            script.replace(
                POSIX_DEEPLINK_TAIL,
                &format!(
                    "  local cli={quoted}\n  [ -n \"${{CC_SWITCH_CLI:-}}\" ] && cli=\"$CC_SWITCH_CLI\"\n  \"$cli\" profile activate \"$name\" --scope \"$scope\" --yes --quiet || true\n"
                ),
            )
        }
        HookShell::Fish => {
            let quoted = format!("'{}'", program.replace('\\', r"\\").replace('\'', r"\'"));
            script.replace(
                FISH_DEEPLINK_TAIL,
                &format!(
                    "    set -l cli {quoted}\n    set -q CC_SWITCH_CLI; and set cli $CC_SWITCH_CLI\n    $cli profile activate $name --scope $scope --yes --quiet\n"
                ),
            )
        }
        HookShell::Pwsh => {
            let quoted = format!("'{}'", program.replace('\'', "''"));
            script.replace(
                PWSH_DEEPLINK_TAIL,
                &format!(
                    "    $cli = if ($env:CC_SWITCH_CLI) {{ $env:CC_SWITCH_CLI }} else {{ {quoted} }}\n    & $cli profile activate $name --scope $scope --yes --quiet\n"
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_hook_replaces_the_deeplink_in_every_shell() {
        for shell in ["bash", "zsh", "fish", "pwsh"] {
            let script = hook_script_cli(HookShell::parse(shell).unwrap(), "/opt/cc switch/cli");
            assert!(!script.contains("ccswitch://"), "{shell}: {script}");
            assert!(script.contains("profile activate"), "{shell}");
            assert!(script.contains("--yes"), "{shell}");
            assert!(script.contains("CC_SWITCH_CLI"), "{shell}");
        }
    }

    /// The CLI flavour of the bash hook calls the CLI once per project.
    #[test]
    fn bash_cli_hook_calls_the_cli_with_yes() {
        if !bash_available() {
            eprintln!("bash not available, skipping");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("proj");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            project.join(PROJECT_FILE),
            "profile = \"My Proj\"\nscope = \"codex\"\n",
        )
        .unwrap();
        let log = root.path().join("calls.log");
        let cli = root.path().join("fake cli.sh");
        std::fs::write(
            &cli,
            format!("#!/bin/sh\necho \"$*\" >> '{}'\n", log.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let hook = root.path().join("hook.sh");
        std::fs::write(
            &hook,
            hook_script_cli(HookShell::Bash, &cli.to_string_lossy()),
        )
        .unwrap();
        let script = format!(
            "source '{}'; cd '{}'; __cc_switch_hook; __cc_switch_hook",
            hook.display(),
            project.display()
        );
        let out = std::process::Command::new("bash")
            .args(["--noprofile", "--norc", "-c", &script])
            .env_remove("CC_SWITCH_PROFILE")
            .env_remove("CC_SWITCH_CLI")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        assert_eq!(
            calls.trim(),
            "profile activate My Proj --scope codex --yes --quiet"
        );
    }

    #[test]
    fn project_file_is_found_in_ancestors() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("a/b/c");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            root.path().join("a").join(PROJECT_FILE),
            "profile = \"Client X\"\nscope = \"codex\"\n",
        )
        .unwrap();
        let (path, file) = find_project_file(&nested).unwrap();
        assert!(path.ends_with("a/.cc-switch.toml"));
        assert_eq!(file.profile, "Client X");
        assert_eq!(file.scope.as_deref(), Some("codex"));
        assert!(find_project_file(root.path()).is_none());
    }

    #[test]
    fn invalid_project_file_is_ignored() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(PROJECT_FILE), "profile = [").unwrap();
        assert!(find_project_file(root.path()).is_none());
    }

    #[test]
    fn export_documents_are_validated() {
        let ok = serde_json::json!({
            "format": EXPORT_FORMAT, "version": 1, "name": "P", "payload": {}
        });
        assert_eq!(parse_export(&ok.to_string()).unwrap().name, "P");
        let wrong = serde_json::json!({"format": "x", "version": 1, "name": "P", "payload": {}});
        assert!(parse_export(&wrong.to_string()).is_err());
        let newer = serde_json::json!({
            "format": EXPORT_FORMAT, "version": 99, "name": "P", "payload": {}
        });
        assert!(parse_export(&newer.to_string()).is_err());
    }

    #[test]
    fn export_import_round_trip() {
        let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
        let state = AppState::new(db);
        let mut payload = ProfilePayload::default();
        payload.providers.claude = Some("prov-1".into());
        let original = Profile {
            id: "orig".into(),
            name: "Client X".into(),
            payload: serde_json::to_string(&payload).unwrap(),
            sort_order: None,
            created_at: Some(1),
            updated_at: Some(1),
        };
        state.db.save_profile(&original).unwrap();

        let json = export_profile(&state, "orig").unwrap();
        let imported = import_profile(&state, &json).unwrap();
        assert_ne!(imported.id, "orig");
        assert_eq!(imported.name, "Client X (2)", "name clash gets a suffix");
        let back: ProfilePayload = serde_json::from_str(&imported.payload).unwrap();
        assert_eq!(back, payload);
        assert_eq!(
            find_by_name(&state, "client x").unwrap().unwrap().id,
            "orig"
        );
    }

    fn bash_available() -> bool {
        std::process::Command::new("bash")
            .arg("--version")
            .output()
            .is_ok()
    }

    /// Runs the generated bash hook in a real shell with a fake opener.
    #[test]
    fn bash_hook_opens_activation_link_once_per_project() {
        if !bash_available() {
            eprintln!("bash not available, skipping");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("proj/sub");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(
            root.path().join("proj").join(PROJECT_FILE),
            "profile = \"My Proj\"\n",
        )
        .unwrap();
        let hook = root.path().join("hook.sh");
        std::fs::write(&hook, hook_script(HookShell::Bash)).unwrap();
        let log = root.path().join("opened.log");
        let opener = root.path().join("opener.sh");
        std::fs::write(
            &opener,
            format!("#!/bin/sh\necho \"$1\" >> '{}'\n", log.display()),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = format!(
            "source '{hook}'; cd '{project}'; __cc_switch_hook; cd ..; __cc_switch_hook; cd '{root}'; __cc_switch_hook; wait",
            hook = hook.display(),
            project = project.display(),
            root = root.path().display(),
        );
        let out = std::process::Command::new("bash")
            .args(["--noprofile", "--norc", "-c", &script])
            .env("CC_SWITCH_OPEN", &opener)
            .env_remove("CC_SWITCH_PROFILE")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let opened = std::fs::read_to_string(&log).unwrap_or_default();
        let lines: Vec<&str> = opened.lines().collect();
        assert_eq!(
            lines.len(),
            1,
            "opened once while staying in the project: {opened}"
        );
        assert_eq!(
            lines[0],
            "ccswitch://v1/import?resource=profile&action=activate&scope=claude&name=My%20Proj"
        );
    }

    #[test]
    fn zsh_hook_runs_when_zsh_is_available() {
        if std::process::Command::new("zsh")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("zsh not available, skipping");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let hook = root.path().join("hook.zsh");
        std::fs::write(&hook, hook_script(HookShell::Zsh)).unwrap();
        let out = std::process::Command::new("zsh")
            .args(["-f", "-c", &format!("source '{}'", hook.display())])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn every_shell_has_a_hook() {
        for shell in ["bash", "zsh", "fish", "pwsh"] {
            let script = hook_script(HookShell::parse(shell).unwrap());
            assert!(script.contains(".cc-switch.toml"), "{shell}");
            assert!(
                script.contains("resource=profile&action=activate"),
                "{shell}"
            );
        }
        assert!(HookShell::parse("tcsh").is_err());
    }
}
