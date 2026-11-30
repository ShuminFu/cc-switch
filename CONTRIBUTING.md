# Contributing to CC Switch

> [中文版本](#贡献指南)

Thank you for your interest in contributing to CC Switch! Please read our [Code of Conduct](./CODE_OF_CONDUCT.md) before participating.

## How to Contribute

There are many ways to contribute:

- **Report bugs** — Found something broken? [Open a bug report](https://github.com/farion1231/cc-switch/issues/new?template=bug_report.yml).
- **Suggest features** — Have an idea? [Submit a feature request](https://github.com/farion1231/cc-switch/issues/new?template=feature_request.yml).
- **Improve docs** — Spot a typo or missing info? [Report a doc issue](https://github.com/farion1231/cc-switch/issues/new?template=doc_issue.yml).
- **Contribute code** — Fix bugs or implement features via pull requests.
- **Translate** — Help us improve translations for English, Chinese, and Japanese.

> **Security vulnerabilities**: Please do NOT use public issues. See our [Security Policy](./SECURITY.md) instead.

## Development Setup

### Prerequisites

- Node.js 18+ and pnpm 8+
- Rust 1.85+ and Cargo
- [Tauri 2.0 prerequisites](https://v2.tauri.app/start/prerequisites/)

### Quick Start

```bash
# Install dependencies
pnpm install

# Start development server with hot reload
pnpm dev
```

### Useful Commands

| Command | Description |
|---------|-------------|
| `pnpm dev` | Start dev server (hot reload) |
| `pnpm build` | Production build |
| `pnpm typecheck` | TypeScript type checking |
| `pnpm test:unit` | Run unit tests |
| `pnpm lint` | ESLint check |
| `pnpm format` | Format code (Prettier) |
| `pnpm format:check` | Check code formatting |

For Rust backend:

```bash
cd src-tauri
cargo fmt        # Format Rust code
cargo clippy     # Run linter
cargo test       # Run tests
```

## Code Style

- **Frontend**: Prettier for formatting, ESLint for linting, strict TypeScript (`pnpm typecheck`)
- **Backend**: `cargo fmt` for formatting, `cargo clippy` for linting
- **Tauri 2.0**: Command names must use camelCase

Run all checks before submitting:

```bash
pnpm typecheck && pnpm format:check && pnpm test:unit
cd src-tauri && cargo fmt --check && cargo clippy && cargo test
```

## Pull Request Guidelines

1. **Open an issue first** for new features — PRs for features that are not a good fit may be closed.
2. **Fork and branch** — Create a feature branch from `main` (e.g., `feat/my-feature` or `fix/issue-123`).
3. **Keep PRs focused** — One feature or fix per PR. Avoid unrelated changes.
4. **Follow the PR template** — Fill in the summary, related issue, and checklist.

### PR Checklist

- [ ] `pnpm typecheck` passes
- [ ] `pnpm format:check` passes
- [ ] `cargo clippy` passes (if Rust code changed)
- [ ] Updated i18n files if user-facing text changed

### Commit Convention

We use [Conventional Commits](https://www.conventionalcommits.org/):

```
feat(provider): add support for new provider
fix(tray): resolve menu not updating after switch
docs(readme): update installation instructions
ci: add format check workflow
chore(deps): update dependencies
```

## AI-Assisted Contributions

We welcome AI-assisted contributions, but **the responsibility stays with you**. AI tools lower the cost of writing code — they do not lower the cost of reviewing it. Maintainers are not obligated to clean up AI-generated output.

By submitting a PR, you agree to the following:

1. **You have read and understood your code.** You must be able to explain any line in your PR. If you cannot, it is not ready for review.
2. **You have tested it yourself.** Every change must be verified locally — not just "it looks right." Do not submit code for platforms or features you cannot test.
3. **PRs must be small and focused.** One issue, one PR. Large, sprawling, multi-topic PRs will be closed.
4. **Open an issue first.** Drive-by PRs with no prior discussion — especially AI-generated ones — may be closed without review.
5. **Maintainers may close without explanation.** PRs that appear to be unreviewed AI output — hallucinated fixes, unnecessary refactors, bulk changes with no context — may be closed at the maintainer's discretion.

**In short**: AI is a tool, not a substitute for understanding. Use it to help you contribute better, not to shift work onto maintainers.

## Adding a New App

Everything CC Switch does with an app's live configuration goes through one
registry: `src-tauri/src/services/app_registry.rs` (`AppLiveConfig`). Services
(proxy takeover and backup, MCP sync, skills, reachability checks, config
paths) look the app up there instead of matching on `AppType`. To add an app:

1. Add the `AppType` variant (`src-tauri/src/app_config.rs`) and a config
   module next to the existing ones (e.g. `src-tauri/src/foo_config.rs`) with
   its path helpers and read / write functions.
2. Implement the parts it supports:
   - `AppLive` (`services/provider/live/registry.rs`): validate, write and read
     the live snapshot, common-config handling.
   - Proxy takeover, if the local proxy can take the app over: one module
     `services/proxy/apps/foo.rs` (declared in `services/proxy/apps/mod.rs`)
     with a `TakeoverLive` impl — live read / write, takeover field rewriting,
     placeholder cleanup and detection, token sync, and optionally the
     hot-switch hooks. Backup, bulk takeover, restore, status and token sync
     at proxy start iterate the registry, so nothing else in
     `services/proxy/` changes.
   - `AdditiveLive` (`services/provider/live.rs`) if several providers coexist
     in its live config.
3. Add one entry to `REGISTRY` in `app_registry.rs` naming those
   implementations, its MCP projection (`crate::mcp::sync_single_server_to_foo`
   / `remove_server_from_foo`, or `None`), skills directory, prompts support,
   config paths and reachability base URL.
4. Run `cargo test app_registry services::proxy::tests::takeover`: the first
   checks that every `AppType` has exactly one consistent entry, that no
   service matches on every `AppType` outside the registry, and prints the
   updated `src/config/appCapabilities.json` for the frontend if the
   capability table changed; the second checks that backup and takeover cover
   exactly the registry's takeover-capable apps.

## Internationalization (i18n)

CC Switch supports three languages. When modifying user-facing text:

1. Update **all three** locale files:
   - `src/locales/en/translation.json`
   - `src/locales/zh/translation.json`
   - `src/locales/ja/translation.json`
2. Use the `t()` function from i18next for all UI text.
3. Never hardcode user-facing strings.
4. Backend (Rust) messages that reach the UI (command errors, dialogs) go through
   `crate::tr!("key", name = value)` with the key added to every
   `src-tauri/locales/{zh,zh-TW,en,ja}.json`; they render in the UI language.
   `pnpm check:i18n` fails on new Chinese-only literals outside log macros.

## Questions?

- [Open a question](https://github.com/farion1231/cc-switch/issues/new?template=question.yml)
- [GitHub Discussions](https://github.com/farion1231/cc-switch/discussions)

---

# 贡献指南

> [English Version](#contributing-to-cc-switch)

感谢你对 CC Switch 的贡献兴趣！参与之前请阅读我们的[行为准则](./CODE_OF_CONDUCT.md)。

## 如何贡献

你可以通过多种方式参与贡献：

- **报告 Bug** — 发现问题？[提交 Bug 报告](https://github.com/farion1231/cc-switch/issues/new?template=bug_report.yml)。
- **建议功能** — 有想法？[提交功能请求](https://github.com/farion1231/cc-switch/issues/new?template=feature_request.yml)。
- **改进文档** — 发现错误或缺失？[报告文档问题](https://github.com/farion1231/cc-switch/issues/new?template=doc_issue.yml)。
- **贡献代码** — 通过 Pull Request 修复 Bug 或实现新功能。
- **翻译** — 帮助改进英文、中文和日文的翻译。

> **安全漏洞**：请不要使用公开 Issue 报告。请参阅我们的[安全策略](./SECURITY.md)。

## 开发环境搭建

### 前提条件

- Node.js 18+ 和 pnpm 8+
- Rust 1.85+ 和 Cargo
- [Tauri 2.0 开发环境](https://v2.tauri.app/start/prerequisites/)

### 快速开始

```bash
# 安装依赖
pnpm install

# 启动开发服务器（热重载）
pnpm dev
```

### 常用命令

| 命令 | 说明 |
|------|------|
| `pnpm dev` | 启动开发服务器（热重载） |
| `pnpm build` | 构建生产版本 |
| `pnpm typecheck` | TypeScript 类型检查 |
| `pnpm test:unit` | 运行单元测试 |
| `pnpm lint` | ESLint 检查 |
| `pnpm format` | 格式化代码（Prettier） |
| `pnpm format:check` | 检查代码格式 |

Rust 后端命令：

```bash
cd src-tauri
cargo fmt        # 格式化 Rust 代码
cargo clippy     # 运行 Clippy 检查
cargo test       # 运行测试
```

## 代码规范

- **前端**：使用 Prettier 格式化、ESLint 检查、严格 TypeScript（`pnpm typecheck`）
- **后端**：使用 `cargo fmt` 格式化、`cargo clippy` 检查
- **Tauri 2.0**：命令名必须使用 camelCase

提交前运行所有检查：

```bash
pnpm typecheck && pnpm format:check && pnpm test:unit
cd src-tauri && cargo fmt --check && cargo clippy && cargo test
```

## Pull Request 指南

1. **先开 Issue 讨论** — 新功能请先开 Issue，不适合项目方向的 PR 可能会被关闭。
2. **Fork 并创建分支** — 从 `main` 创建功能分支（如 `feat/my-feature` 或 `fix/issue-123`）。
3. **保持 PR 专注** — 每个 PR 只做一件事，避免无关改动。
4. **遵循 PR 模板** — 填写概述、关联 Issue 和检查清单。

### PR 检查清单

- [ ] `pnpm typecheck` 通过
- [ ] `pnpm format:check` 通过
- [ ] `cargo clippy` 通过（如修改了 Rust 代码）
- [ ] 如修改了用户可见文本，已更新国际化文件

### 提交信息规范

我们使用 [Conventional Commits](https://www.conventionalcommits.org/)：

```
feat(provider): add support for new provider
fix(tray): resolve menu not updating after switch
docs(readme): update installation instructions
ci: add format check workflow
chore(deps): update dependencies
```

## AI 辅助贡献

我们欢迎 AI 辅助的贡献，但**责任始终在你身上**。AI 工具降低了写代码的成本，但并没有降低 review 的成本。维护者没有义务替你清理 AI 的产出。

提交 PR 即表示你同意以下规则：

1. **你已阅读并理解了你的代码。** 你必须能解释 PR 中的每一行。如果做不到，说明还没准备好提交 review。
2. **你已亲自测试过。** 每个改动都必须在本地验证——而不是"看起来对"。不要提交你自己无法测试的平台或功能的代码。
3. **PR 必须小而聚焦。** 一个 Issue 对应一个 PR。大而散、跨多个主题的 PR 会被直接关闭。
4. **先开 Issue 讨论。** 没有事先讨论的"路过式 PR"——尤其是 AI 生成的——可能会被直接关闭。
5. **维护者可以直接关闭。** 看起来是未经审阅的 AI 产出的 PR——虚构的修复、不必要的重构、缺乏上下文的批量改动——维护者可自行决定关闭。

**一句话总结**：AI 是工具，不是理解力的替代品。用它来帮助你更好地贡献，而不是把工作转移给维护者。

## 新增应用

CC Switch 对各应用 live 配置的所有操作都经过同一个注册表：
`src-tauri/src/services/app_registry.rs`（`AppLiveConfig`）。各服务（代理接管与备份、MCP 同步、Skills、连通性检测、配置路径）都在注册表中查找应用，而不是对 `AppType` 做 `match`。新增应用时：

1. 添加 `AppType` 变体（`src-tauri/src/app_config.rs`），并在现有模块旁新增该应用的配置模块（如 `src-tauri/src/foo_config.rs`），提供路径与读写函数。
2. 实现它支持的部分：
   - `AppLive`（`services/provider/live/registry.rs`）：校验、写入与读取 live 快照，通用配置处理。
   - 代理接管（本地代理可接管该应用时）：新增一个模块 `services/proxy/apps/foo.rs`（在 `services/proxy/apps/mod.rs` 中声明），实现 `TakeoverLive`——live 读写、接管字段改写、占位符清理与检测、Token 同步，以及可选的热切换钩子。备份、批量接管、恢复、状态和启动时的 Token 同步都遍历注册表，`services/proxy/` 其余部分无需改动。
   - `AdditiveLive`（`services/provider/live.rs`）：多个供应商共存于 live 配置时实现。
3. 在 `app_registry.rs` 的 `REGISTRY` 中添加一条记录，写明上述实现、MCP 投影（`crate::mcp::sync_single_server_to_foo` / `remove_server_from_foo`，或 `None`）、Skills 目录、Prompts 支持、配置路径和连通性检测的 base URL。
4. 运行 `cargo test app_registry services::proxy::tests::takeover`：前者检查每个 `AppType` 都有且仅有一条一致的记录、注册表之外没有服务对所有 `AppType` 做 `match`，并在能力表变化时输出前端 `src/config/appCapabilities.json` 应更新成的内容；后者检查备份与接管恰好覆盖注册表中支持接管的应用。

## 国际化（i18n）

CC Switch 支持三种语言。修改用户可见文本时：

1. **同时更新三个**语言文件：
   - `src/locales/en/translation.json`
   - `src/locales/zh/translation.json`
   - `src/locales/ja/translation.json`
2. 所有 UI 文本使用 i18next 的 `t()` 函数。
3. 不要硬编码用户可见的字符串。
4. 后端（Rust）返回给界面的文案（命令错误、对话框）使用
   `crate::tr!("key", name = value)`，并在 `src-tauri/locales/{zh,zh-TW,en,ja}.json`
   中补齐该 key；文案会按界面语言渲染。`pnpm check:i18n` 会拦截日志宏之外新增的纯中文字面量。

## 有疑问？

- [提问](https://github.com/farion1231/cc-switch/issues/new?template=question.yml)
- [GitHub 讨论区](https://github.com/farion1231/cc-switch/discussions)
