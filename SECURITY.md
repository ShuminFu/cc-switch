# Security Policy / 安全策略

## Supported Versions / 支持的版本

Only the latest release of CC Switch receives security updates.

仅最新版本的 CC Switch 会收到安全更新。

| Version / 版本 | Supported / 是否支持 |
|----------------|---------------------|
| Latest 3.x     | ✅ Yes / 是          |
| < 3.0          | ❌ No / 否           |

## Reporting a Vulnerability / 报告漏洞

**Please do NOT report security vulnerabilities through public GitHub issues.**

**请不要通过公开的 GitHub Issue 报告安全漏洞。**

Instead, please report them through [GitHub Security Advisories](https://github.com/farion1231/cc-switch/security/advisories/new).

请通过 [GitHub 安全公告](https://github.com/farion1231/cc-switch/security/advisories/new) 进行报告。

When reporting, please include:

报告时请包含以下信息：

- A description of the vulnerability / 漏洞描述
- Steps to reproduce / 复现步骤
- Potential impact / 潜在影响
- Affected versions / 受影响版本

## Response Timeline / 响应时间

- **Acknowledgment / 确认**: within 48 hours / 48 小时内
- **Initial assessment / 初步评估**: within 7 days / 7 天内
- **Fix for critical issues / 关键问题修复**: within 14 days / 14 天内

## Disclosure Policy / 披露政策

We follow a coordinated disclosure process:

我们遵循协调披露流程：

1. The reporter submits the vulnerability privately. / 报告者私下提交漏洞。
2. We confirm and work on a fix. / 我们确认并修复漏洞。
3. A patch release is published. / 发布修复版本。
4. The vulnerability is publicly disclosed. / 公开披露漏洞详情。

Reporters will be credited in the release notes unless they prefer to remain anonymous.

除非报告者希望匿名，否则将在发布说明中致谢。

## Security Model / 安全模型

CC Switch is a local desktop app that manages API credentials for AI coding CLIs. The trust boundaries below describe what it protects and what it relies on.

### What is stored where

| Data | Location | Protection |
|---|---|---|
| Provider API keys | OS keychain (macOS Keychain, Windows Credential Manager, Secret Service); the DB keeps `ccs-secret:v1:` references | falls back to plaintext in the DB (with a warning in Settings) when no keychain is available or the option is off |
| MCP/skills/prompts config | `~/.cc-switch/cc-switch.db` (SQLite) | file mode `0600` (tightened on startup); not encrypted at rest |
| App settings; WebDAV password, S3 secret, sync passphrase | `~/.cc-switch/settings.json`; the secrets in the OS keychain | `0600`, written atomically |
| Deleted items (trash) | `~/.cc-switch/trash/*.json` | `0600`; snapshots contain the provider's keys in plaintext for 30 days |
| Live CLI configs (`~/.claude/settings.json`, `~/.codex/auth.json`, ...) | each CLI's own directory | new files `0600`; existing files keep their mode. CLIs need plaintext keys here |
| Sync payloads (WebDAV/S3) | remote storage you configure | optional end-to-end encryption (Argon2id + XChaCha20-Poly1305) with a sync passphrase; without one, transport TLS only and the payload contains provider keys |
| Logs | `~/.cc-switch/logs` | request/response bodies are redacted and truncated |

### Local proxy

* Binds to `127.0.0.1` by default. Every route forwards requests with the **real** provider credentials.
* When bound to a non-loopback address (e.g. `0.0.0.0`), requests from other machines must present the per-install access token (`Authorization: Bearer` / `x-api-key`); the settings UI shows a warning and the token. Requests from this machine are unaffected.
* The Claude Desktop gateway routes require their own gateway token.

### Deeplinks (`ccswitch://`)

Deeplinks come from untrusted web pages. Every import is shown in a confirmation dialog first. MCP server imports show the full command line and environment variable names and warn that a local program will run; specs are validated before they are saved, and `enabled=false` imports nothing into live configs. Skill archives are extracted with path-traversal (zip-slip) and size checks.

### Usage scripts

User-provided JavaScript for usage queries runs in an embedded QuickJS runtime without filesystem access, limited to 32 MB of memory and 10 s per evaluation; outgoing requests are restricted to HTTPS and the provider's base URL.

### Recommendations

* Keep the proxy on `127.0.0.1` unless you need LAN access.
* Set a sync passphrase (Settings → Advanced → Cloud sync) so WebDAV/S3 storage only holds ciphertext; otherwise treat it as holding your API keys.
* Review deeplink import dialogs before confirming, especially MCP commands.

## Security Updates / 安全更新

Security fixes are released as patch versions and announced via [GitHub Releases](https://github.com/farion1231/cc-switch/releases). We recommend always updating to the latest version.

安全修复通过补丁版本发布，并通过 [GitHub Releases](https://github.com/farion1231/cc-switch/releases) 通知。建议始终更新到最新版本。

## Verifying downloads

* **Updater:** every update is checked against the minisign key embedded in the app before it is installed.
* **macOS:** `codesign --verify --deep --strict --verbose=2 "/Applications/CC Switch.app"` and `spctl -a -vv "/Applications/CC Switch.app"` should report a Developer ID signature and notarization.
* **Windows** (once Authenticode signing is enabled, see docs/dev/releasing.md): open the file's Properties → Digital Signatures, or run `signtool verify /pa CC-Switch-<version>-Windows.msi`.
* **Linux** (once package signing is enabled):
  ```bash
  curl -LO https://github.com/farion1231/cc-switch/releases/latest/download/cc-switch-release-key.asc
  gpg --import cc-switch-release-key.asc
  gpg --verify CC-Switch-<version>-Linux-x86_64.deb.asc CC-Switch-<version>-Linux-x86_64.deb
  sudo rpm --import cc-switch-release-key.asc && rpm --checksig CC-Switch-<version>-Linux-x86_64.rpm
  ```
  Check that `gpg --fingerprint` shows this fingerprint for the imported key:

  <!-- release-key-fingerprint -->
Release key fingerprint: _not published yet (Linux signing is not active)_
<!-- /release-key-fingerprint -->
* **Command-line tool (`cc-switch-cli`)**: the macOS binary is signed with the same Developer ID as the app and notarized (`codesign -dv cc-switch-cli`, `spctl --assess --type install cc-switch-cli`); the Windows `.exe` carries the Authenticode signature; the Linux binary has a detached `.asc` verified like the packages above.
* **Maintainers** can check a whole release at once: `gh release download <tag> --dir dl && node scripts/verify-release.mjs --assets dl` (docs/dev/releasing.md).

