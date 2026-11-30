//! REF-16: the "one-click install" text shown in Settings → Tools.
//!
//! Built from the same install commands `run_tool_lifecycle_action` executes,
//! so the copyable snippet can no longer drift from what the backend runs.

#[cfg(target_os = "windows")]
use super::{tool_installations::static_fallback_command_for, tool_lifecycle::ToolLifecycleAction};

/// Tools in display order, with their display names.
const INSTALLABLE_TOOLS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("grok", "Grok Build"),
    ("opencode", "OpenCode"),
    ("openclaw", "OpenClaw"),
    ("hermes", "Hermes"),
];

fn install_command(tool: &str) -> String {
    #[cfg(not(target_os = "windows"))]
    {
        super::tool_installations::install_command_for(tool)
    }
    #[cfg(target_os = "windows")]
    {
        static_fallback_command_for(tool, ToolLifecycleAction::Install)
    }
}

pub(super) fn one_click_install_commands() -> String {
    INSTALLABLE_TOOLS
        .iter()
        .map(|(tool, name)| format!("# {name}\n{}", install_command(tool)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Install commands for every supported CLI, one `# Name` header per tool.
#[tauri::command]
pub async fn get_one_click_install_commands() -> Result<String, String> {
    Ok(one_click_install_commands())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_every_tool_with_its_install_command() {
        let text = one_click_install_commands();
        for (tool, name) in INSTALLABLE_TOOLS {
            assert!(text.contains(&format!("# {name}\n")), "missing {name}");
            assert!(text.contains(&install_command(tool)), "missing {tool}");
        }
        assert!(text.contains("@openai/codex"));
    }
}
