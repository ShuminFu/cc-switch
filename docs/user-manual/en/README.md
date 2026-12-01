# CC Switch User Manual

> All-in-One Assistant for Claude Code / Claude Desktop / Codex / Gemini CLI / OpenCode / OpenClaw / Hermes

## Table of Contents

```
CC Switch User Manual
│
├── 1. Getting Started
│   ├── 1.1 Introduction
│   ├── 1.2 Installation Guide
│   ├── 1.3 Interface Overview
│   ├── 1.4 Quick Start
│   ├── 1.5 Personalization
│   └── 1.6 Portable Mode
│
├── 2. Provider Management
│   ├── 2.1 Add Provider
│   ├── 2.2 Switch Provider
│   ├── 2.3 Edit Provider
│   ├── 2.4 Sort & Duplicate
│   ├── 2.5 Usage Query
│   ├── 2.6 Claude Desktop
│   ├── 2.7 Grok Build
│   ├── 2.8 Local Models
│   └── 2.9 More Apps & Plugins
│
├── 3. Extensions
│   ├── 3.1 MCP Server Management
│   ├── 3.2 Prompts Management
│   ├── 3.3 Skills Management
│   ├── 3.4 Session Manager
│   ├── 3.5 Workspace & Memory
│   ├── 3.6 Projects
│   ├── 3.7 Project Sharing & Directory Activation
│   └── 3.8 Hooks, Permissions & Codex Profiles
│
├── 4. Proxy & High Availability
│   ├── 4.1 Proxy Service
│   ├── 4.2 App Takeover
│   ├── 4.3 Failover
│   ├── 4.4 Usage Statistics
│   └── 4.5 Model Test
│
├── 5. FAQ
│   ├── 5.1 Configuration Files
│   ├── 5.2 FAQ
│   ├── 5.3 Deep Link Protocol
│   ├── 5.4 Environment Variable Conflicts
│   └── 5.5 Error Codes
│
├── 6. Security, Sync & Updates
│   ├── 6.1 Secure Storage (Keychain)
│   ├── 6.2 Encrypted Sync
│   ├── 6.3 Trash & Undo
│   ├── 6.4 Activity Center
│   ├── 6.5 Update Channels
│   └── 6.6 Remote Preset Catalog
│
└── 7. Automation
    ├── 7.1 Command Line (cc-switch-cli)
    ├── 7.2 Raycast, Alfred & PowerToys
    ├── 7.3 VS Code Extension
    └── 7.4 JetBrains Plugin
```

## File List

### 1. Getting Started

| File | Description |
|------|-------------|
| [1.1-introduction.md](./1-getting-started/1.1-introduction.md) | Introduction, core features, supported platforms |
| [1.2-installation.md](./1-getting-started/1.2-installation.md) | Windows/macOS/Linux installation guide |
| [1.3-interface.md](./1-getting-started/1.3-interface.md) | Interface layout, navigation bar, provider cards |
| [1.4-quickstart.md](./1-getting-started/1.4-quickstart.md) | 5-minute quick start tutorial |
| [1.5-settings.md](./1-getting-started/1.5-settings.md) | Language, theme, directories, cloud sync settings |
| [1.6-portable.md](./1-getting-started/1.6-portable.md) | Portable mode: all data next to the program, no keychain |

### 2. Provider Management

| File | Description |
|------|-------------|
| [2.1-add.md](./2-providers/2.1-add.md) | Using presets, custom configuration, universal providers |
| [2.2-switch.md](./2-providers/2.2-switch.md) | Main UI switching, tray switching, activation methods |
| [2.3-edit.md](./2-providers/2.3-edit.md) | Edit configuration, modify API Key, backfill mechanism |
| [2.4-sort-duplicate.md](./2-providers/2.4-sort-duplicate.md) | Drag-to-reorder, duplicate provider, delete |
| [2.5-usage-query.md](./2-providers/2.5-usage-query.md) | Usage query, remaining balance, multi-plan display |
| [2.6-claude-desktop.md](./2-providers/2.6-claude-desktop.md) | Claude Desktop third-party providers, direct mode, and model mapping |
| [2.7-grok-build.md](./2-providers/2.7-grok-build.md) | Grok Build providers, MCP, proxy and sessions |
| [2.8-local-models.md](./2-providers/2.8-local-models.md) | Ollama / LM Studio / llama.cpp detection and one-click providers |
| [2.9-more-apps.md](./2-providers/2.9-more-apps.md) | Qwen Code, Crush, Goose, Aider and declarative plugins |

### 3. Extensions

| File | Description |
|------|-------------|
| [3.1-mcp.md](./3-extensions/3.1-mcp.md) | MCP protocol, add servers, app binding |
| [3.2-prompts.md](./3-extensions/3.2-prompts.md) | Create presets, activate/switch, smart backfill |
| [3.3-skills.md](./3-extensions/3.3-skills.md) | Discover skills, install/uninstall, repository management |
| [3.4-sessions.md](./3-extensions/3.4-sessions.md) | Session Manager: browse, search, resume, delete sessions |
| [3.5-workspace.md](./3-extensions/3.5-workspace.md) | Workspace files and daily memory (OpenClaw) |
| [3.6-projects.md](./3-extensions/3.6-projects.md) | Projects: switch provider / MCP / Skills / memory snapshots |
| [3.7-project-sharing.md](./3-extensions/3.7-project-sharing.md) | Share projects as JSON, `.cc-switch.toml` and shell hooks for per-directory activation |
| [3.8-hooks-permissions.md](./3-extensions/3.8-hooks-permissions.md) | Claude Code hooks, permission / sandbox presets, Codex profiles |

### 4. Proxy & High Availability

| File | Description |
|------|-------------|
| [4.1-service.md](./4-proxy/4.1-service.md) | Start proxy, configuration, running status |
| [4.2-routing.md](./4-proxy/4.2-routing.md) | App routing, configuration changes, status indicators |
| [4.3-failover.md](./4-proxy/4.3-failover.md) | Failover queue, circuit breaker, health status |
| [4.4-usage.md](./4-proxy/4.4-usage.md) | Usage statistics, trend charts, pricing configuration |
| [4.5-model-test.md](./4-proxy/4.5-model-test.md) | Model test, health check, latency testing |

### 5. FAQ

| File | Description |
|------|-------------|
| [5.1-config-files.md](./5-faq/5.1-config-files.md) | CC Switch storage, CLI configuration file formats |
| [5.2-questions.md](./5-faq/5.2-questions.md) | Frequently asked questions |
| [5.3-deeplink.md](./5-faq/5.3-deeplink.md) | Deep link protocol, generation and usage |
| [5.4-env-conflict.md](./5-faq/5.4-env-conflict.md) | Environment variable conflict detection and resolution |
| [5.5-errors.md](./5-faq/5.5-errors.md) | When something fails: error codes and what to do |

### 6. Security, Sync & Updates

| File | Description |
|------|-------------|
| [6.1-secure-storage.md](./6-security-sync/6.1-secure-storage.md) | OS keychain for secrets, export with/without keys, downgrade steps |
| [6.2-encrypted-sync.md](./6-security-sync/6.2-encrypted-sync.md) | End-to-end encrypted WebDAV/S3 sync with a passphrase |
| [6.3-trash.md](./6-security-sync/6.3-trash.md) | Undo deletions, restore deleted providers and MCP servers |
| [6.4-activity.md](./6-security-sync/6.4-activity.md) | Activity center and per-type system notifications |
| [6.5-updates.md](./6-security-sync/6.5-updates.md) | Stable/beta update channels and localized release notes |
| [6.6-catalog.md](./6-security-sync/6.6-catalog.md) | Signed remote preset and pricing catalog, how to disable it |

### 7. Automation

| File | Description |
|------|-------------|
| [7.1-cli.md](./7-automation/7.1-cli.md) | `cc-switch-cli`, shell completions, dialog-free project hook, local API |
| [7.2-launchers.md](./7-automation/7.2-launchers.md) | Raycast, Alfred and PowerToys commands: install steps |
| [7.3-vscode.md](./7-automation/7.3-vscode.md) | VS Code extension: status bar and quick provider switch |
| [7.4-jetbrains.md](./7-automation/7.4-jetbrains.md) | JetBrains plugin: status bar, provider switch and project pin |

## Quick Links

- **New users**: Start with [1.1 Introduction](./1-getting-started/1.1-introduction.md)
- **Installation issues**: See [1.2 Installation Guide](./1-getting-started/1.2-installation.md)
- **Configure providers**: See [2.1 Add Provider](./2-providers/2.1-add.md)
- **Use Claude Desktop**: See [2.6 Claude Desktop](./2-providers/2.6-claude-desktop.md)
- **Using proxy**: See [4.1 Proxy Service](./4-proxy/4.1-service.md)
- **Having trouble**: See [5.2 FAQ](./5-faq/5.2-questions.md)
- **Protect your keys**: See [6.1 Secure Storage](./6-security-sync/6.1-secure-storage.md)
- **An error code appeared**: See [5.5 Error Codes](./5-faq/5.5-errors.md)

## Version Information

- Documentation version: v3.16.0
- Last updated: 2026-05-29
- Applicable to CC Switch v3.16.0+

### v3.16.0 Highlights

- **Codex Chat Completions routing**: route Chat-only providers such as DeepSeek, Kimi, GLM, and MiniMax through Codex. See [2.1 Add Provider](./2-providers/2.1-add.md)
- **Managed CLI tool lifecycle**: install, update, update all, and diagnose Claude / Codex / Gemini / OpenCode / OpenClaw / Hermes from Settings / About. See [1.5 Personalization](./1-getting-started/1.5-settings.md)
- **Provider and model refresh**: new partner presets, refreshed default models and pricing, Claude Opus 4.8 defaults, and GPT 5.5 defaults where applicable
- **Routing support badges**: Claude Code / Codex provider cards indicate whether a provider can be served through Local Routing
- **Codex OAuth live model discovery**: ChatGPT Codex providers fetch available models from the ChatGPT backend on demand
- **Filter-driven Usage Hero**: shows cache-normalized real total tokens and cache hit rate, updating with date / provider / model filters — see [4.4 Usage Statistics](./4-proxy/4.4-usage.md)
- **Lightweight Mode**: Destroys the main window when minimizing to tray — near-zero idle footprint. See [1.5 Personalization](./1-getting-started/1.5-settings.md)
- **Quota & Balance Display**: Official subscriptions (Claude/Codex/Gemini/Copilot/Codex OAuth) auto-display quotas; Token Plan and third-party balances use built-in templates with one-click enable — see [2.5 Usage Query](./2-providers/2.5-usage-query.md)
- **Codex OAuth Reverse Proxy**: Reuse your ChatGPT account's Codex service inside Claude Code — see [2.1 Add Provider](./2-providers/2.1-add.md)
- **Per-App Tray Submenus**: Claude / Codex / Gemini submenus show the current provider and available usage summaries — see [2.2 Switch Provider](./2-providers/2.2-switch.md)
- **Skills Discovery & Batch Updates**: SHA-256 update detection, batch updates, skills.sh public registry search — see [3.3 Skills Management](./3-extensions/3.3-skills.md)
- **Full URL Endpoint Mode**: Advanced option to treat `base_url` as the full upstream endpoint — see [2.1 Add Provider](./2-providers/2.1-add.md)
- **OpenCode / OpenClaw / Hermes Stream Check Coverage**: Stream Check covers Claude / Codex / Gemini / OpenCode / OpenClaw / Hermes — see [4.5 Model Test](./4-proxy/4.5-model-test.md)

## Contributing

Feel free to submit Issues or PRs to improve the documentation:

- [GitHub Issues](https://github.com/farion1231/cc-switch/issues)
- [GitHub Repository](https://github.com/farion1231/cc-switch)
