//! The CLI's commands and options, described once (QA-05): `--help` is
//! printed from here, and `docs/reference/cli.md` is generated from it
//! (`cli/tests.rs` fails when the reference, the parser, the completions or
//! the local API method list drift from it).

#[cfg_attr(not(test), allow(dead_code))]
pub struct CliCommand {
    pub usage: &'static str,
    pub summary: &'static str,
    /// Local API methods it calls ([`crate::local_api::spec::METHODS`]).
    pub methods: &'static [&'static str],
    /// An argument list the parser accepts.
    pub example: &'static [&'static str],
}

pub struct CliOption {
    pub flag: &'static str,
    pub summary: &'static str,
}

const fn cmd(
    usage: &'static str,
    summary: &'static str,
    methods: &'static [&'static str],
    example: &'static [&'static str],
) -> CliCommand {
    CliCommand {
        usage,
        summary,
        methods,
        example,
    }
}

pub const COMMANDS: &[CliCommand] = &[
    cmd(
        "status",
        "Show whether the app is running and where data lives",
        &["app.info"],
        &["status"],
    ),
    cmd(
        "list [APP]",
        "List providers (all apps, or one app)",
        &["apps.list", "providers.list"],
        &["list", "claude"],
    ),
    cmd(
        "switch <APP> <PROVIDER>",
        "Switch APP to PROVIDER (id or name)",
        &["providers.switch"],
        &["switch", "claude", "DeepSeek"],
    ),
    cmd(
        "profile list",
        "List projects",
        &["profiles.list"],
        &["profile", "list"],
    ),
    cmd(
        "profile activate <PROJECT>",
        "Activate a project (id or name)",
        &["profiles.activate"],
        &["profile", "activate", "Client X"],
    ),
    cmd(
        "proxy status",
        "Show the local proxy status",
        &["proxy.status"],
        &["proxy", "status"],
    ),
    cmd(
        "proxy start",
        "Start the local proxy",
        &["proxy.start"],
        &["proxy", "start"],
    ),
    cmd(
        "proxy stop [--restore]",
        "Stop the local proxy (--restore: end takeovers and restore live configs)",
        &["proxy.stop"],
        &["proxy", "stop", "--restore"],
    ),
    cmd(
        "usage today [APP]",
        "Show today's usage",
        &["usage.today"],
        &["usage", "today", "codex"],
    ),
    cmd(
        "budgets",
        "Show budgets and their spend in the current period",
        &["budgets.list"],
        &["budgets"],
    ),
    cmd(
        "budgets save <FILE>",
        "Replace all budgets with the JSON list in FILE (team-locked budgets cannot change)",
        &["budgets.save"],
        &["budgets", "save", "budgets.json"],
    ),
    cmd(
        "session cost <SESSION>",
        "Show requests, tokens and cost logged for a session id",
        &["sessions.cost"],
        &["session", "cost", "abc-123"],
    ),
    cmd(
        "mcp list",
        "List MCP servers and the apps they are enabled for",
        &["mcp.list"],
        &["mcp", "list"],
    ),
    cmd(
        "mcp enable|disable <SERVER> <APP>",
        "Enable / disable an MCP server for APP",
        &["mcp.toggle"],
        &["mcp", "enable", "fetch", "claude"],
    ),
    cmd(
        "prompts list <APP>",
        "List APP's prompts (* = enabled)",
        &["prompts.list"],
        &["prompts", "list", "claude"],
    ),
    cmd(
        "prompts enable|disable <APP> <PROMPT>",
        "Enable / disable a prompt",
        &["prompts.enable"],
        &["prompts", "disable", "claude", "Reviewer"],
    ),
    cmd(
        "pin list [--dir DIR]",
        "Providers pinned for the project in DIR (default: current folder)",
        &["pins.list"],
        &["pin", "list"],
    ),
    cmd(
        "pin set <APP> <PROVIDER> [--dir DIR]",
        "Pin PROVIDER for APP in the project, without switching (AG-01)",
        &["pins.set"],
        &["pin", "set", "claude", "Kimi", "--dir", "/tmp"],
    ),
    cmd(
        "pin remove <APP> [--dir DIR]",
        "Remove the project's pin for APP",
        &["pins.remove"],
        &["pin", "remove", "claude"],
    ),
    cmd(
        "events [EVENT...] [--count N]",
        "Print events from the running app as they happen (all, or the named ones; stop after N)",
        &["events.subscribe", "events.unsubscribe"],
        &["events", "provider-switched", "--count", "1"],
    ),
    cmd(
        "proxy serve [--listen ADDR[:PORT]] [--data-dir DIR] [--require-key] [--log-level LEVEL]",
        "Run the proxy without the app: a headless service, stopped with SIGINT/SIGTERM (MO-01)",
        &[],
        &["proxy", "serve", "--listen", "0.0.0.0:15721", "--require-key"],
    ),
    cmd(
        "run [--app APP] [--provider <PROVIDER>] [--cwd DIR] [-- ARGS...]",
        "Start APP's CLI once with PROVIDER, without switching (claude, codex, gemini, grokbuild; default claude; without --provider: the project's pin, AG-01)",
        &[],
        &["run", "--provider", "DeepSeek", "--", "--help"],
    ),
    cmd(
        "hook <SHELL>",
        "Print the project hook for bash|zsh|fish|pwsh",
        &[],
        &["hook", "zsh"],
    ),
    cmd(
        "statusline",
        "Claude Code status line: reads its JSON on stdin and prints provider, session cost, today and budget",
        &[],
        &["statusline"],
    ),
    cmd(
        "statusline install|uninstall",
        "Add / remove it in ~/.claude/settings.json",
        &[],
        &["statusline", "install"],
    ),
    cmd(
        "completions <SHELL>",
        "Print shell completions for bash|zsh|fish|pwsh",
        &[],
        &["completions", "fish"],
    ),
];

pub const OPTIONS: &[CliOption] = &[
    CliOption {
        flag: "--scope <SCOPE>",
        summary: "Project scope: claude (default), codex, claude-desktop",
    },
    CliOption {
        flag: "--dir <DIR>",
        summary: "Project folder for pin commands (default: current folder)",
    },
    CliOption {
        flag: "--restore",
        summary: "proxy stop: end every takeover and restore the live configs",
    },
    CliOption {
        flag: "--count <N>",
        summary: "events: stop after N events",
    },
    CliOption {
        flag: "-y, --yes",
        summary: "Do not ask for confirmation (required when not on a terminal)",
    },
    CliOption {
        flag: "-q, --quiet",
        summary: "Print only errors",
    },
    CliOption {
        flag: "--json",
        summary: "Print machine-readable JSON",
    },
    CliOption {
        flag: "--direct",
        summary: "Work on the database even if the app is running",
    },
    CliOption {
        flag: "--remote",
        summary: "Fail instead of opening the database when the app is closed",
    },
    CliOption {
        flag: "--ssh <[USER@]HOST>",
        summary: "Run the command on HOST over ssh (cc-switch-cli --json there, MO-07)",
    },
    CliOption {
        flag: "--ssh-cli <PATH>",
        summary: "cc-switch-cli on the remote host (default: cc-switch-cli)",
    },
    CliOption {
        flag: "-h, --help",
        summary: "Show this help",
    },
    CliOption {
        flag: "-V, --version",
        summary: "Show the version",
    },
];

const COLUMN: usize = 31;
const WIDTH: usize = 86;

/// `text` wrapped to [`WIDTH`] columns, continuation lines indented.
fn wrap(text: &str, indent: usize) -> String {
    let mut out = String::new();
    let mut line = 0;
    for word in text.split(' ') {
        if line > 0 && indent + line + 1 + word.len() > WIDTH {
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            line = 0;
        }
        if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(word);
        line += word.len();
    }
    out
}

fn entry(out: &mut String, left: &str, right: &str) {
    let indent = 4 + COLUMN;
    if left.len() < COLUMN {
        out.push_str(&format!("    {left:<COLUMN$}{}\n", wrap(right, indent)));
    } else {
        out.push_str(&format!(
            "    {left}\n{}{}\n",
            " ".repeat(indent),
            wrap(right, indent)
        ));
    }
}

/// `--help`.
pub fn usage() -> String {
    let mut out = String::from(
        "cc-switch-cli — control CC Switch from the terminal\n\nUSAGE:\n    cc-switch-cli [OPTIONS] <COMMAND>\n\nCOMMANDS:\n",
    );
    for c in COMMANDS {
        entry(&mut out, c.usage, c.summary);
    }
    out.push_str("\nOPTIONS:\n");
    for o in OPTIONS {
        entry(&mut out, o.flag, o.summary);
    }
    out.push_str(&format!(
        "\nAPPS: {}\n",
        crate::local_api::spec::APPS.join(", ")
    ));
    out
}

/// The generated part of `docs/reference/cli.md`.
#[cfg(test)]
pub fn render_markdown() -> String {
    let mut out = String::from("| Command | What it does | Local API |\n|---|---|---|\n");
    for c in COMMANDS {
        let methods: Vec<String> = c.methods.iter().map(|m| format!("`{m}`")).collect();
        out.push_str(&format!(
            "| `{}` | {} | {} |\n",
            c.usage.replace('|', "\\|"),
            c.summary.replace('|', "\\|"),
            if methods.is_empty() {
                "–".to_string()
            } else {
                methods.join(", ")
            }
        ));
    }
    out.push_str("\n| Option | |\n|---|---|\n");
    for o in OPTIONS {
        out.push_str(&format!("| `{}` | {} |\n", o.flag, o.summary));
    }
    out.push_str(&format!(
        "\n`APP` is one of {}.\n",
        crate::local_api::spec::APPS
            .iter()
            .map(|a| format!("`{a}`"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out
}
