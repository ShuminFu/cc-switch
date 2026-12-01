# Contributing to CC Switch

> [中文版本](#贡献指南)

Thank you for your interest in contributing to CC Switch! Please read our [Code of Conduct](./CODE_OF_CONDUCT.md) before participating.

## How to Contribute

There are many ways to contribute:

- **Report bugs** — Found something broken? [Open a bug report](https://github.com/farion1231/cc-switch/issues/new?template=bug_report.yml) and attach the diagnostics bundle (Settings → About → Export diagnostics).
- **Suggest features** — Have an idea? [Submit a feature request](https://github.com/farion1231/cc-switch/issues/new?template=feature_request.yml).
- **Improve docs** — Spot a typo or missing info? [Report a doc issue](https://github.com/farion1231/cc-switch/issues/new?template=doc_issue.yml).
- **Contribute code** — Fix bugs or implement features via pull requests.
- **Translate** — Help us improve the English, Simplified Chinese, Traditional Chinese, Japanese and German translations.

> **Security vulnerabilities**: Please do NOT use public issues. See our [Security Policy](./SECURITY.md) instead.

## Development Setup

New to the code base? Start with [ARCHITECTURE.md](./ARCHITECTURE.md) (backend/frontend map, adapters, protocol codec, IPC and query keys) and [RELEASING.md](./RELEASING.md).

### Prerequisites

- Node.js 22.12 or newer (`.nvmrc`; `nvm use` picks it up) and pnpm 10 (pinned in `package.json#packageManager`; run `corepack enable` to use it)
- Rust 1.95, installed automatically by rustup from `rust-toolchain.toml`
- [Tauri 2.0 prerequisites](https://v2.tauri.app/start/prerequisites/)

### Quick Start

```bash
# Install dependencies
pnpm install

# Start development server with hot reload
pnpm dev
```

### Useful Commands

| Command                | Description                                                                                                   |
| ---------------------- | ------------------------------------------------------------------------------------------------------------- |
| `pnpm gate`            | Every CI check, step for step (`--fast`, `--web`, `--rust`, `--list`)                                         |
| `pnpm dev`             | Start dev server (hot reload)                                                                                 |
| `pnpm build`           | Production build                                                                                              |
| `pnpm typecheck`       | TypeScript type checking                                                                                      |
| `pnpm test:unit`       | Run unit tests                                                                                                |
| `pnpm lint`            | ESLint (`src`, `tests`, `scripts`, `e2e`, build configs)                                                      |
| `pnpm format`          | Format code (Prettier, same file set as lint)                                                                 |
| `pnpm format:check`    | Check code formatting                                                                                         |
| `pnpm check:i18n`      | Locale key parity, used keys exist, no hard-coded UI copy                                                     |
| `pnpm check:toolchain` | Workflows and READMEs use the Node/pnpm/Rust versions from `.nvmrc`, `package.json` and `rust-toolchain.toml` |
| `pnpm check:docs`      | Guides and user manual in English, Chinese and Japanese; paths in this file exist                             |
| `pnpm check:comments`  | Comments in added lines are English                                                                           |
| `pnpm check:bundle`    | Startup JavaScript budget (after `pnpm build:renderer`)                                                       |
| `pnpm gen:ipc-types`   | Regenerate `src/types/generated/ipc.ts` after changing Rust IPC types                                         |
| `pnpm test:coverage`   | Unit tests with coverage                                                                                      |
| `pnpm test:e2e`        | Desktop UI e2e suite (see `e2e/smoke.test.mjs` for prerequisites)                                             |

For the Rust backend (`src-tauri/`):

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

Integration tests live in one binary, `src-tauri/tests/it/` (add a module to `src-tauri/tests/it/main.rs`, not a new file under `src-tauri/tests/`). `src-tauri/.cargo/config.toml.example` shows an opt-in faster linker setup.

### Before You Push

`pnpm gate` runs what `.github/workflows/ci.yml` runs, in the same order, and prints a timing summary. `pnpm gate --fast` runs the static checks only (a few minutes). On a small machine:

```bash
VITEST_MAX_WORKERS=2 CARGO_BUILD_JOBS=2 pnpm gate
```

## Code Style

- **Frontend**: Prettier for formatting, ESLint for linting, strict TypeScript (`pnpm typecheck`)
- **Backend**: `cargo fmt` for formatting, `cargo clippy` for linting
- **Tauri 2.0**: Command names must use camelCase
- **Colours**: use theme tokens (`bg-background`, `text-foreground`, `text-muted-foreground`, `bg-muted`, `border-border`, …), not raw `gray-*` / `white` / `black` classes (ESLint)
- **UI copy**: every user-visible string, including `title` / `aria-label` / `placeholder`, goes through `t()` and all five locale files (`pnpm check:i18n`)
- **Comments**: new comments are written in English (`pnpm check:comments`); no commented-out code (ESLint)

## Pull Request Guidelines

1. **Open an issue first** for new features — PRs for features that are not a good fit may be closed.
2. **Fork and branch** — Create a feature branch from `main` (e.g., feat/my-feature or fix/issue-123).
3. **Keep PRs focused** — One feature or fix per PR. Avoid unrelated changes.
4. **Follow the PR template** — Fill in the summary, related issue, and checklist.

### PR Checklist

- [ ] `pnpm gate` passes (it covers typecheck, format, lint, i18n, docs, unit tests, bundle budget, `cargo fmt`, clippy and `cargo test`)
- [ ] Tests added or updated for the change
- [ ] User-facing text goes through `t()` in all five locales
- [ ] Docs, the user manual (en/zh/ja) and the `[Unreleased]` section of `CHANGELOG.md` updated if behaviour changed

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

## Internationalization (i18n)

CC Switch ships five languages: English, Simplified Chinese, Traditional Chinese, Japanese and German. When modifying user-facing text:

1. Add the key to **all five** locale files (`src/i18n/locales/{en,zh,zh-TW,ja,de}.json`) with a real translation; do not pass a `defaultValue`.
2. Copy of a lazily loaded feature goes in `src/i18n/features/<feature>/<lng>.json` (one file per language) and is loaded with the feature's chunk through `withFeatureLocale` (`src/i18n/featureLocales.ts`), so it does not grow the startup bundle.
3. Use the `t()` function from i18next for all UI text; never hard-code user-facing strings.
4. Run `pnpm check:i18n`. Tests that assert English copy load it with `useEnLocale` (`tests/utils/enLocale.ts`). See `docs/i18n.md` for the translation workflow.

## Questions?

- [Open a question](https://github.com/farion1231/cc-switch/issues/new?template=question.yml)
- [GitHub Discussions](https://github.com/farion1231/cc-switch/discussions)

---

# 贡献指南

> [English Version](#contributing-to-cc-switch)

感谢你对 CC Switch 的贡献兴趣！参与之前请阅读我们的[行为准则](./CODE_OF_CONDUCT.md)。

## 如何贡献

你可以通过多种方式参与贡献：

- **报告 Bug** — 发现问题？[提交 Bug 报告](https://github.com/farion1231/cc-switch/issues/new?template=bug_report.yml)，并附上诊断包（设置 → 关于 → 导出诊断信息）。
- **建议功能** — 有想法？[提交功能请求](https://github.com/farion1231/cc-switch/issues/new?template=feature_request.yml)。
- **改进文档** — 发现错误或缺失？[报告文档问题](https://github.com/farion1231/cc-switch/issues/new?template=doc_issue.yml)。
- **贡献代码** — 通过 Pull Request 修复 Bug 或实现新功能。
- **翻译** — 帮助改进英文、简体中文、繁体中文、日文和德文的翻译。

> **安全漏洞**：请不要使用公开 Issue 报告。请参阅我们的[安全策略](./SECURITY.md)。

## 开发环境搭建

第一次接触代码？请先阅读 [ARCHITECTURE.md](./ARCHITECTURE.md)（前后端结构、适配器、协议编解码、IPC 与 query key）和 [RELEASING.md](./RELEASING.md)。

### 前提条件

- Node.js 22.12 或更高版本（见 `.nvmrc`，可用 `nvm use`）和 pnpm 10（由 `package.json#packageManager` 锁定，执行 `corepack enable` 即可使用）
- Rust 1.95，rustup 会按 `rust-toolchain.toml` 自动安装
- [Tauri 2.0 开发环境](https://v2.tauri.app/start/prerequisites/)

### 快速开始

```bash
# 安装依赖
pnpm install

# 启动开发服务器（热重载）
pnpm dev
```

### 常用命令

| 命令                   | 说明                                                                                                    |
| ---------------------- | ------------------------------------------------------------------------------------------------------- |
| `pnpm gate`            | 逐步执行与 CI 相同的全部检查（`--fast`、`--web`、`--rust`、`--list`）                                   |
| `pnpm dev`             | 启动开发服务器（热重载）                                                                                |
| `pnpm build`           | 构建生产版本                                                                                            |
| `pnpm typecheck`       | TypeScript 类型检查                                                                                     |
| `pnpm test:unit`       | 运行单元测试                                                                                            |
| `pnpm lint`            | ESLint 检查（`src`、`tests`、`scripts`、`e2e` 和构建配置）                                              |
| `pnpm format`          | 格式化代码（Prettier，文件范围与 lint 相同）                                                            |
| `pnpm format:check`    | 检查代码格式                                                                                            |
| `pnpm check:i18n`      | 语言文件键一致、使用的键存在、没有硬编码文案                                                            |
| `pnpm check:toolchain` | 检查 workflow 和 README 使用 `.nvmrc`、`package.json`、`rust-toolchain.toml` 声明的 Node/pnpm/Rust 版本 |
| `pnpm check:docs`      | 检查指南和用户手册都有英文、中文、日文版本，且本文提到的路径都存在                                      |
| `pnpm check:comments`  | 新增代码行中的注释使用英文                                                                              |
| `pnpm check:bundle`    | 启动 JavaScript 体积预算（需先执行 `pnpm build:renderer`）                                              |
| `pnpm gen:ipc-types`   | 修改 Rust IPC 类型后重新生成 `src/types/generated/ipc.ts`                                               |
| `pnpm test:coverage`   | 运行单元测试并生成覆盖率报告                                                                            |
| `pnpm test:e2e`        | 桌面 UI 端到端测试（前置条件见 `e2e/smoke.test.mjs`）                                                   |

Rust 后端（`src-tauri/`）命令：

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

集成测试统一放在一个测试二进制 `src-tauri/tests/it/` 中（在 `src-tauri/tests/it/main.rs` 中添加模块，不要在 `src-tauri/tests/` 下新建文件）。`src-tauri/.cargo/config.toml.example` 提供可选的更快链接器配置。

### 推送之前

`pnpm gate` 按相同顺序执行 `.github/workflows/ci.yml` 中的检查，并输出耗时汇总。`pnpm gate --fast` 只执行静态检查（几分钟）。在配置较低的机器上：

```bash
VITEST_MAX_WORKERS=2 CARGO_BUILD_JOBS=2 pnpm gate
```

## 代码规范

- **前端**：使用 Prettier 格式化、ESLint 检查、严格 TypeScript（`pnpm typecheck`）
- **后端**：使用 `cargo fmt` 格式化、`cargo clippy` 检查
- **Tauri 2.0**：命令名必须使用 camelCase
- **颜色**：使用主题 token（`bg-background`、`text-foreground`、`text-muted-foreground`、`bg-muted`、`border-border` 等），不要使用原始的 `gray-*` / `white` / `black` 类（ESLint 检查）
- **界面文案**：所有用户可见文本（包括 `title` / `aria-label` / `placeholder`）都通过 `t()` 并写入五个语言文件（`pnpm check:i18n`）
- **注释**：新增注释使用英文（`pnpm check:comments`）；不要提交被注释掉的代码（ESLint 检查）

## Pull Request 指南

1. **先开 Issue 讨论** — 新功能请先开 Issue，不适合项目方向的 PR 可能会被关闭。
2. **Fork 并创建分支** — 从 `main` 创建功能分支（如 feat/my-feature 或 fix/issue-123）。
3. **保持 PR 专注** — 每个 PR 只做一件事，避免无关改动。
4. **遵循 PR 模板** — 填写概述、关联 Issue 和检查清单。

### PR 检查清单

- [ ] `pnpm gate` 通过（包含类型检查、格式、lint、i18n、文档、单元测试、体积预算、`cargo fmt`、clippy 和 `cargo test`）
- [ ] 已为改动添加或更新测试
- [ ] 用户可见文本已通过 `t()` 并写入全部五种语言
- [ ] 如行为有变化，已更新文档、用户手册（中英日）和 `CHANGELOG.md` 的 `[Unreleased]` 部分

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

## 国际化（i18n）

CC Switch 提供五种语言：英文、简体中文、繁体中文、日文和德文。修改用户可见文本时：

1. 在**全部五个**语言文件（`src/i18n/locales/{en,zh,zh-TW,ja,de}.json`）中添加该键并提供真实翻译；不要传 `defaultValue`。
2. 懒加载功能的文案放在 `src/i18n/features/<feature>/<lng>.json`（每种语言一个文件），通过 `withFeatureLocale`（`src/i18n/featureLocales.ts`）随功能代码块一起加载，不会增大启动包体积。
3. 所有 UI 文本使用 i18next 的 `t()` 函数；不要硬编码用户可见的字符串。
4. 运行 `pnpm check:i18n`。断言英文文案的测试用 `useEnLocale`（`tests/utils/enLocale.ts`）加载文案。翻译流程见 `docs/i18n.md`。

## 有疑问？

- [提问](https://github.com/farion1231/cc-switch/issues/new?template=question.yml)
- [GitHub 讨论区](https://github.com/farion1231/cc-switch/discussions)
