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

- **Node.js 22+** and **pnpm 10** — the exact pnpm version is pinned in
  `package.json` (`packageManager`); `corepack enable` picks it up.
- **Rust 1.95** — pinned in `rust-toolchain.toml`; `rustup` installs it (with
  `rustfmt` and `clippy`) the first time you run `cargo` in the repo.
- [Tauri 2.0 prerequisites](https://v2.tauri.app/start/prerequisites/) (on Linux:
  `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`,
  `librsvg2-dev`, `libsoup-3.0-dev`, `libssl-dev`).
- Optional: [`cargo-nextest`](https://nexte.st) (CI's test runner) and
  [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny).

### Quick Start

```bash
# Install dependencies
pnpm install

# Start development server with hot reload
pnpm dev

# Run every check CI runs (frontend + backend)
pnpm check:all
```

### Useful Commands

| Command | Description |
|---------|-------------|
| `pnpm dev` | Start dev server (hot reload) |
| `pnpm build` | Production build |
| `pnpm check:all` | Everything CI's checks run, in CI's order, including `test:coverage` with its thresholds (`--frontend` / `--backend` for one side) |
| `pnpm typecheck` | TypeScript type checking |
| `pnpm lint` | ESLint; per-rule warnings may not exceed `.eslint-baseline.json` |
| `pnpm format` / `pnpm format:check` | Format / check formatting (Prettier) |
| `pnpm check:i18n` | Locale key parity, no inline fallbacks, backend message catalogs, zh-TW wording |
| `pnpm check:a11y` | Icon-only buttons have a name, every dialog has a description |
| `pnpm check:test-sleeps` | No test sleeps longer than 100 ms |
| `pnpm check:knip` | No unused files, exports or dependencies (knip, config in `knip.jsonc`) |
| `pnpm test:unit` | Unit tests (Vitest) |
| `pnpm test:coverage` | Unit tests with a coverage report (`coverage/`) |
| `pnpm test:e2e:smoke` | End-to-end smoke test of a built app through tauri-driver (see `tests/e2e/`) |
| `pnpm test:e2e:clients` | Claude Code / Codex / Gemini CLI through the proxy (needs the CLIs installed) |

For the Rust backend (from the repo root):

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --bins --tests -- -D warnings
scripts/check-rust-unwraps.sh            # non-test unwrap()/expect() count may not grow
cargo test --manifest-path src-tauri/Cargo.toml                   # or: cargo nextest run
cargo test --manifest-path src-tauri/Cargo.toml --features test-hooks   # + fault-injection tests
(cd src-tauri && cargo deny check advisories licenses bans sources)
```

**Tests never touch your OS keychain.** Unit tests compile the keychain out, and
the integration tests' shared setup (`src-tauri/tests/support.rs`) sets
`CC_SWITCH_DISABLE_KEYCHAIN=1`; `pnpm check:all` sets it for the whole run. Set
it yourself when you run a dev build that should not use the keychain.

The end-to-end harness (`tests/e2e/`) drives a debug build with
`tauri-driver`: `pnpm tauri build --debug --no-bundle`, install `tauri-driver`
(`cargo install tauri-driver --locked`) and WebKitWebDriver
(`webkit2gtk-driver`), then on Linux run
`xvfb-run -a dbus-run-session -- pnpm test:e2e:smoke`.

## Code Style

- **Frontend**: Prettier for formatting, ESLint for linting, strict TypeScript (`pnpm typecheck`)
- **Backend**: `cargo fmt` for formatting, `cargo clippy` for linting (`src-tauri/clippy.toml` bans a few APIs, e.g. `std::fs::write` in shipped code)
- **Tauri 2.0**: Command names must use camelCase

Run all checks before submitting:

```bash
pnpm check:all
```

## Pull Request Guidelines

1. **Open an issue first** for new features — PRs for features that are not a good fit may be closed.
2. **Fork and branch** — Create a feature branch from `main` (e.g., `feat/my-feature` or `fix/issue-123`).
3. **Keep PRs focused** — One feature or fix per PR. Avoid unrelated changes.
4. **Follow the PR template** — Fill in the summary, related issue, and checklist.

### PR Checklist

- [ ] `pnpm check:all` passes (or at least the side you changed: `--frontend` / `--backend`)
- [ ] Updated all four locale files if user-facing text changed
- [ ] Added or updated tests for the change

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

Every app CC Switch manages is registered in one place: the
`for_each_app!` list in `src-tauri/src/apps/mod.rs`. Everything per-app lives
in that app's module `src-tauri/src/apps/<app>.rs` as one `AppEntry`
(`ENTRY`): ids, display name and parsing aliases, capability flags, config
paths, prompt file, MCP projection, proxy profile, deep-link and usage
credential shapes, tray section, plus the trait implementations it points
at (`AppLive`, and `AdditiveLive` / `TakeoverLive` when supported). The
`AppType` enum, its string tables and every "one field per app" structure
(`McpApps`, `SkillApps`, `PromptRoot`, `VisibleApps`, current-provider
settings, ...) are generated from that list. Generic code asks the registry
(`AppType::entry()`, `services::app_registry::get`) and never names an app.
To add an app:

1. Create `src-tauri/src/apps/foo.rs` with `pub(crate) static ENTRY: AppEntry`
   and an `AppLive` impl (validate / write / read the live config; override
   the provider-service hooks such as `normalize_settings` or `after_switch`
   only where the app differs). `apps/hermes.rs` is a complete example. If
   several providers coexist in its live config, also implement
   `AdditiveLive` and set `additive`; for proxy takeover implement
   `TakeoverLive` and set `takeover`.
2. Add one line `Foo => foo,` to `for_each_app!` in `src-tauri/src/apps/mod.rs`.
3. Run `cargo test app_registry apps::tests`. It checks that the entry is
   consistent, that no generic code dispatches on concrete apps (match arms,
   `matches!`, comparisons or if-chains on `AppType::X`, anywhere in the
   crate), and prints the new `src/config/appCapabilities.json` for the
   frontend; paste it there.

Only if the app supports them:

- MCP servers or skills (`mcp: Some(..)`, `skills: true`): their enable flags
  are stored in `enabled_<app>` columns of `mcp_servers` / `skills`; add a
  numbered schema migration in `src-tauri/src/database/schema.rs` that adds
  the column(s). The DAOs pick the columns up from the registry.
- Proxy takeover: besides `TakeoverLive`, the app needs its `proxy_config`
  row (schema migration) and request routing in `src-tauri/src/proxy/`.
  Backup, bulk takeover, restore, status and token sync already iterate the
  registry; `cargo test services::proxy::tests::takeover` checks they cover
  exactly the takeover-capable apps.

## Internationalization (i18n)

CC Switch supports four languages (English, Simplified Chinese, Traditional
Chinese, Japanese). When modifying user-facing text:

1. Update **all four** locale files in `src/i18n/locales/`: `en.json`,
   `zh.json`, `zh-TW.json`, `ja.json` (`pnpm check:i18n` enforces parity).
2. Use the `t()` function from i18next for all UI text.
3. Never hardcode user-facing strings.
4. Backend (Rust) messages that reach the UI (command errors, dialogs) go through
   `crate::tr!("key", name = value)` with the key added to every
   `src-tauri/locales/{zh,zh-TW,en,ja}.json`; they render in the UI language.
   `pnpm check:i18n` fails on new Chinese-only literals outside log macros.

### Traditional Chinese (Taiwan) glossary

`src/i18n/locales/zh-TW.json` and `src-tauri/locales/zh-TW.json` use Taiwan
Mandarin, not character-converted mainland Chinese. `pnpm check:i18n` runs
`scripts/check-zh-tw.mjs`, which flags Simplified-only characters and the
mainland terms below; add a legitimate use to its `ALLOWED_PHRASES` or
`ALLOWLIST` (with a reason) rather than rewording around it.

| English | Use | Not |
| --- | --- | --- |
| settings, config, configure | 設定 (file: 設定檔) | 設置, 配置 |
| default | 預設 | 默認 |
| data / database | 資料 / 資料庫 | 數據 / 數據庫 |
| server / client | 伺服器 / 用戶端 | 服務器 / 客戶端 |
| file / folder / directory | 檔案 / 資料夾 / 目錄 | 文件, 文件夾 |
| documentation | 文件, 說明文件 | 文檔 |
| network / address / URL / port | 網路 / 位址 / 網址 or URL / 連接埠 | 網絡 / 地址 / 端口, 埠 alone |
| local (this computer) | 本機 (本機路由, 本機代理) | 本地 |
| current | 目前 | 當前 |
| session | 工作階段 | 會話 |
| connection, connect | 連線 | 連接 |
| response / request header / body | 回應 / 標頭 / 主體 | 響應 / 頭 / 體 |
| timeout | 逾時 | 超時 |
| token (credential) | 權杖; LLM usage stays Token / tokens | 令牌 |
| key / certificate / credentials | 金鑰 (API Key stays) / 憑證 / 憑證 | 密鑰, 憑據 |
| account / login / logout | 帳號 / 登入 / 登出 | 賬號, 帳戶 / 登錄 |
| import / export | 匯入 / 匯出 | 導入 / 導出 |
| cache / clipboard / string / character | 快取 / 剪貼簿 / 字串 / 字元 | 緩存 / 剪貼板 / 字符串 / 字符 |
| parameter / identifier / type | 參數 / 識別碼 / 類型 (程式型別 only for code types) | 引數 / 標識 |
| plugin / script / program / thread | 外掛 / 腳本 / 程式 / 執行緒 | 插件 / 指令碼 / 程序 / 線程 |
| command / command line | 指令 / 命令列 | 命令 (alone) |
| load / get, fetch / save | 載入 / 取得 / 儲存 | 加載 / 獲取 / 保存 |
| open / click / enable / disable | 開啟 / 點選 / 啟用 / 停用 | 打開 / 點擊 / 激活 / 禁用 |
| exit, quit / restart / reset | 結束 / 重新啟動 / 重設 | 退出 / 重啟 / 重置 |
| restore / override / match | 還原 / 覆寫 / 符合 | 恢復 (backups) / 覆蓋 / 匹配 |
| list / menu / tray / window | 清單 / 選單 / 系統匣 / 視窗 | 列表 / 菜單 / 托盤 / 窗口 |
| mapping / forward / relay | 對應 / 轉送 / 中繼 | 映射 / 轉發 / 中轉 |
| permission / read-only / temporary | 權限 / 唯讀 / 暫存 | 許可權 / 只讀 / 臨時 |
| circuit breaker | 斷路器 (開啟 / 關閉) | 熔斷 |
| table / column / row (DB) | 資料表 / 欄位 / 資料列 | 表 / 列 / 行 |
| provider / app | 供應商 / 應用程式 | 提供商 / 應用 (alone) |

Characters: 著 (not 着), 裡 (not 裏), 台 (not 臺), 為, 啟, 線, 眾, 群.

Punctuation: full-width （），：；！？ and 「」 (『』 inside) in Chinese prose,
with no space before （ or ：. Keep ASCII inside code, paths, URLs,
`{placeholders}`, product names and example values (`例如：gpt-5`).
Never change `{placeholders}`, product names, code identifiers or keys.

## Repository Layout Notes

- `deplink.html` (repo root) is the deep-link generator published on GitHub
  Pages (`farion1231.github.io/cc-switch/deplink.html`, linked from the user
  manual); it stays at the root so that URL keeps working.
- Design documents live in `docs/design/`, release engineering in
  [`docs/releasing.md`](./docs/releasing.md), the architecture overview in
  [`docs/architecture.md`](./docs/architecture.md).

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

- **Node.js 22+** 和 **pnpm 10** —— pnpm 的确切版本写在 `package.json`
  （`packageManager`）中，执行 `corepack enable` 即可使用。
- **Rust 1.95** —— 由 `rust-toolchain.toml` 固定；首次在仓库中运行 `cargo` 时，
  `rustup` 会自动安装（含 `rustfmt` 和 `clippy`）。
- [Tauri 2.0 开发环境](https://v2.tauri.app/start/prerequisites/)（Linux：
  `libwebkit2gtk-4.1-dev`、`libgtk-3-dev`、`libayatana-appindicator3-dev`、
  `librsvg2-dev`、`libsoup-3.0-dev`、`libssl-dev`）。
- 可选：[`cargo-nextest`](https://nexte.st)（CI 使用的测试运行器）和
  [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny)。

### 快速开始

```bash
# 安装依赖
pnpm install

# 启动开发服务器（热重载）
pnpm dev

# 运行 CI 中的全部检查（前端 + 后端）
pnpm check:all
```

### 常用命令

| 命令 | 说明 |
|------|------|
| `pnpm dev` | 启动开发服务器（热重载） |
| `pnpm build` | 构建生产版本 |
| `pnpm check:all` | 按 CI 的顺序运行 CI 的全部检查，前端测试与 CI 一样跑 `test:coverage`（含覆盖率阈值）（`--frontend` / `--backend` 只跑一侧） |
| `pnpm typecheck` | TypeScript 类型检查 |
| `pnpm lint` | ESLint；各规则的警告数不得超过 `.eslint-baseline.json` |
| `pnpm format` / `pnpm format:check` | 格式化 / 检查格式（Prettier） |
| `pnpm check:i18n` | 语言文件键一致、无内联兜底文案、后端消息目录、繁体中文用词 |
| `pnpm check:a11y` | 纯图标按钮必须有名称，每个对话框必须有描述 |
| `pnpm check:test-sleeps` | 测试中不得休眠超过 100 ms |
| `pnpm check:knip` | 不得存在未使用的文件、导出或依赖（knip，配置见 `knip.jsonc`） |
| `pnpm test:unit` | 单元测试（Vitest） |
| `pnpm test:coverage` | 带覆盖率报告的单元测试（`coverage/`） |
| `pnpm test:e2e:smoke` | 通过 tauri-driver 对构建出的应用做端到端冒烟测试（见 `tests/e2e/`） |
| `pnpm test:e2e:clients` | Claude Code / Codex / Gemini CLI 经代理的端到端测试（需已安装这些 CLI） |

Rust 后端命令（在仓库根目录执行）：

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --bins --tests -- -D warnings
scripts/check-rust-unwraps.sh            # 非测试代码中的 unwrap()/expect() 数量不得增加
cargo test --manifest-path src-tauri/Cargo.toml                   # 或：cargo nextest run
cargo test --manifest-path src-tauri/Cargo.toml --features test-hooks   # 含故障注入测试
(cd src-tauri && cargo deny check advisories licenses bans sources)
```

**测试不会访问你的系统钥匙串。** 单元测试在编译时就去掉了钥匙串，集成测试的公共初始化
（`src-tauri/tests/support.rs`）会设置 `CC_SWITCH_DISABLE_KEYCHAIN=1`，`pnpm check:all`
也会为整个运行设置该变量。运行不应使用钥匙串的开发版本时，请自行设置它。

端到端测试（`tests/e2e/`）通过 `tauri-driver` 驱动调试版本：先执行
`pnpm tauri build --debug --no-bundle`，安装 `tauri-driver`（`cargo install tauri-driver --locked`）
和 WebKitWebDriver（`webkit2gtk-driver`），然后在 Linux 上运行
`xvfb-run -a dbus-run-session -- pnpm test:e2e:smoke`。

## 代码规范

- **前端**：使用 Prettier 格式化、ESLint 检查、严格 TypeScript（`pnpm typecheck`）
- **后端**：使用 `cargo fmt` 格式化、`cargo clippy` 检查（`src-tauri/clippy.toml` 禁用了少数 API，例如发布代码中的 `std::fs::write`）
- **Tauri 2.0**：命令名必须使用 camelCase

提交前运行所有检查：

```bash
pnpm check:all
```

## Pull Request 指南

1. **先开 Issue 讨论** — 新功能请先开 Issue，不适合项目方向的 PR 可能会被关闭。
2. **Fork 并创建分支** — 从 `main` 创建功能分支（如 `feat/my-feature` 或 `fix/issue-123`）。
3. **保持 PR 专注** — 每个 PR 只做一件事，避免无关改动。
4. **遵循 PR 模板** — 填写概述、关联 Issue 和检查清单。

### PR 检查清单

- [ ] `pnpm check:all` 通过（至少通过你修改的一侧：`--frontend` / `--backend`）
- [ ] 如修改了用户可见文本，已更新全部四个语言文件
- [ ] 为改动添加或更新了测试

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

CC Switch 管理的每个应用都只在一处登记：`src-tauri/src/apps/mod.rs` 中的
`for_each_app!` 列表。应用的所有专属信息都放在它自己的模块
`src-tauri/src/apps/<app>.rs` 里，即一个 `AppEntry`（`ENTRY`）：ID、显示名与解析别名、能力标记、配置路径、提示词文件、MCP 投影、代理配置、深链接与用量凭据格式、托盘分区，以及它指向的 trait 实现（`AppLive`，支持时还有 `AdditiveLive` / `TakeoverLive`）。`AppType` 枚举、它的字符串表以及所有"每个应用一个字段"的结构（`McpApps`、`SkillApps`、`PromptRoot`、`VisibleApps`、当前供应商设置等）都由该列表生成。通用代码只查询注册表（`AppType::entry()`、`services::app_registry::get`），从不点名具体应用。新增应用时：

1. 新建 `src-tauri/src/apps/foo.rs`，定义 `pub(crate) static ENTRY: AppEntry` 和一个 `AppLive` 实现（校验、写入、读取 live 配置；只在该应用行为不同时覆盖 `normalize_settings`、`after_switch` 等供应商服务钩子）。完整示例见 `apps/hermes.rs`。若多个供应商共存于其 live 配置，再实现 `AdditiveLive` 并设置 `additive`；支持代理接管时实现 `TakeoverLive` 并设置 `takeover`。
2. 在 `src-tauri/src/apps/mod.rs` 的 `for_each_app!` 中添加一行 `Foo => foo,`。
3. 运行 `cargo test app_registry apps::tests`：检查注册条目是否一致、整个 crate 的通用代码是否对具体应用做分派（对 `AppType::X` 的 match 分支、`matches!`、比较或 if 链），并输出前端 `src/config/appCapabilities.json` 的新内容，将其粘贴进去。

仅当应用支持以下功能时：

- MCP 服务器或 Skills（`mcp: Some(..)`、`skills: true`）：启用标记保存在 `mcp_servers` / `skills` 表的 `enabled_<app>` 列中，需要在 `src-tauri/src/database/schema.rs` 中新增一个带版本号的迁移来添加该列；DAO 会从注册表读取列名。
- 代理接管：除 `TakeoverLive` 外，还需要该应用的 `proxy_config` 行（schema 迁移）以及 `src-tauri/src/proxy/` 中的请求路由。备份、批量接管、恢复、状态与 Token 同步已遍历注册表；`cargo test services::proxy::tests::takeover` 检查它们恰好覆盖支持接管的应用。

## 国际化（i18n）

CC Switch 支持四种语言（英文、简体中文、繁体中文、日文）。修改用户可见文本时：

1. **同时更新四个**语言文件（`src/i18n/locales/` 下的 `en.json`、`zh.json`、
   `zh-TW.json`、`ja.json`；`pnpm check:i18n` 会检查一致性）。
2. 所有 UI 文本使用 i18next 的 `t()` 函数。
3. 不要硬编码用户可见的字符串。
4. 后端（Rust）返回给界面的文案（命令错误、对话框）使用
   `crate::tr!("key", name = value)`，并在 `src-tauri/locales/{zh,zh-TW,en,ja}.json`
   中补齐该 key；文案会按界面语言渲染。`pnpm check:i18n` 会拦截日志宏之外新增的纯中文字面量。
5. 繁体中文（台湾）文案遵循上文英文部分的 “Traditional Chinese (Taiwan) glossary” 词汇表；
   `pnpm check:i18n` 会通过 `scripts/check-zh-tw.mjs` 拦截简体字与大陆用语。

## 有疑问？

- [提问](https://github.com/farion1231/cc-switch/issues/new?template=question.yml)
- [GitHub 讨论区](https://github.com/farion1231/cc-switch/discussions)
