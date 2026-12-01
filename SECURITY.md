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

## Security Updates / 安全更新

Security fixes are released as patch versions and announced via [GitHub Releases](https://github.com/farion1231/cc-switch/releases). We recommend always updating to the latest version.

安全修复通过补丁版本发布，并通过 [GitHub Releases](https://github.com/farion1231/cc-switch/releases) 通知。建议始终更新到最新版本。

## Security Model / 安全模型

CC Switch runs entirely on your computer. This section describes what it protects and where secrets live, so reports can be judged against the intended boundaries.

CC Switch 完全运行在本机。本节说明它保护什么、密钥存放在哪里，便于对照预期的安全边界评估问题。

### Local proxy trust boundary / 本地代理信任边界

The local proxy (default `127.0.0.1:15721`) injects your real provider API keys into every request it forwards, so it must only serve trusted local clients.

- Requests whose `Host` is not a loopback name are rejected while the proxy listens on loopback (DNS-rebinding protection).
- Browser cross-site requests are rejected (web `Origin`, `Sec-Fetch-Site: cross-site`), as are CORS "simple" content types on state-changing methods (`text/plain`, form encodings), so web pages cannot spend your credits through CSRF.
- Every request (except `GET /health`) must carry the per-install access token shown in the proxy settings — as the API key, an `Authorization: Bearer` header or the `x-cc-switch-token` header. Proxy takeover writes it into each client's config automatically. Other devices are refused unless "Allow other devices" is on, and then need their own revocable device token; listening on a non-loopback address also requires an explicit confirmation.
- Claude Desktop gateway routes additionally require their own bearer token, compared in constant time.
- Any process running as your user can already read your CLI config files, so local processes are outside this boundary.

### Where secrets live / 密钥存放位置

| Secret | Location |
|---|---|
| Provider API keys | Encrypted vault `~/.cc-switch/secrets.vault` (XChaCha20-Poly1305, master key in the OS credential store); the database and its backups only hold `ccs-secret://` references. Without a credential store the keys stay in the database (a warning is logged). For the active provider, each CLI's own config file also contains the key by design (written atomically, new files `0600`). Exports and sync snapshots include the keys; enable sync encryption to protect them |
| WebDAV password, S3 secret key, sync encryption passphrase | OS credential store (Keychain / Credential Manager / Secret Service); falls back to `~/.cc-switch/settings.json` (`0600`) when no credential store is available |
| OAuth tokens (Copilot, Codex) | Dedicated store files, always `0600` |
| Database backups | `~/.cc-switch/backups/` (directory `0700`, files `0600`) |

Logs never contain raw deep-link URLs, and upstream response bodies are truncated and redacted before logging. Use **Settings → Advanced → Config health** to check file permissions and copy a redacted diagnostic report.

### Sync / 同步

- Sync snapshots contain the full database, including API keys. Set a sync passphrase (**Settings → Sync → End-to-end encryption**) to encrypt the database snapshot with XChaCha20-Poly1305 under an Argon2id-derived key before upload; the WebDAV/S3 server then only stores ciphertext. Every device needs the same passphrase, and it cannot be recovered.
- Imported SQL (local backups and remote snapshots) runs under a SQLite authorizer that only allows what CC Switch's exporter produces (`CREATE TABLE/INDEX`, `INSERT`, transactions); `ATTACH`, triggers, views, other pragmas and extensions are rejected.
- A downloaded snapshot is staged and compared first: if it would point an existing provider at a different host (a compromised remote could use that to harvest API keys), nothing is applied until you approve exactly those changes.
- Plain-HTTP WebDAV is only allowed for LAN or loopback hosts.

### Untrusted inputs / 不可信输入

- **Deep links** (`ccswitch://`) can come from any web page. Every import shows a confirmation dialog first. Remote `configUrl`s are fetched over HTTPS only, with no redirects, a size cap, and a refusal to connect to private, loopback or link-local addresses. MCP imports show the exact command and warn about shell interpreters, and never enable existing servers for extra apps without an explicit checkbox.
- **Usage scripts** run in an embedded QuickJS sandbox on a worker thread, with a 2 s CPU deadline and memory and stack limits. Template variables (`{{apiKey}}`, `{{baseUrl}}`, …) are never spliced into the script source: each placeholder is replaced by a random identifier-safe token, the values are exposed to the script only through a frozen `vars` object, and the real values are substituted into the resulting request after the script has run. Scripts imported from deep links do not run automatically until you review and save them.
- **Skill archives** are extracted with path-traversal, symlink-escape, entry-count and size checks.
- **The webview** runs under a strict Content-Security-Policy (`src-tauri/tauri.conf.json`, pinned by `tests/config/tauriSecurityConfig.test.ts`): scripts only from the app bundle, images only from the bundle, `data:` and GitHub avatars, network access only to the app's IPC and `https://models.dev`, no plugins (`object-src 'none'`), no `<base>` and no framing. A provider icon or any injected markup therefore cannot load remote content or send data anywhere.

## Verifying a release / 验证发布文件

Every GitHub release (from v3.18 on) carries, next to the installers:

- `SHA256SUMS` — the SHA-256 of every file in the release;
- a **build-provenance attestation** (Sigstore, signed by GitHub Actions) covering every file listed in `SHA256SUMS`, proving it was built by `.github/workflows/release.yml` in this repository from the tagged commit;
- `cc-switch-<tag>-cargo.cdx.json` and `cc-switch-<tag>-npm.cdx.json` — CycloneDX SBOMs of the Rust crates and npm packages that ship in the app;
- `*.sig` — the updater's minisign signatures (checked by the app itself before installing an update).

```sh
TAG=v3.18.0
gh release download "$TAG" --repo farion1231/cc-switch --dir cc-switch-$TAG
cd cc-switch-$TAG

# 1. checksums
sha256sum -c SHA256SUMS            # macOS: shasum -a 256 -c SHA256SUMS

# 2. provenance: built by this repository's release workflow
gh attestation verify CC-Switch-$TAG-Linux-x86_64.AppImage --repo farion1231/cc-switch
gh attestation verify CC-Switch-$TAG-Windows.msi --repo farion1231/cc-switch \
  --signer-workflow farion1231/cc-switch/.github/workflows/release.yml
```

`gh attestation verify` exits non-zero unless the file's digest matches an attestation issued for this repository. On Windows, the MSI and the portable exe are additionally Authenticode-signed (right-click → Properties → Digital Signatures, or `Get-AuthenticodeSignature <file>`); macOS builds are signed with a Developer ID and notarized (`spctl -a -vv "CC Switch.app"`).

每个 GitHub Release（v3.18 起）除安装包外还包含：`SHA256SUMS`（所有文件的 SHA-256）、覆盖这些文件的**构建来源证明**（由 GitHub Actions 通过 Sigstore 签发，证明文件由本仓库的 `release.yml` 从对应标签构建）、CycloneDX 格式的 SBOM（Rust 与 npm 依赖），以及更新器使用的 `*.sig` 签名。用上面的 `sha256sum -c SHA256SUMS` 校验文件完整性，用 `gh attestation verify <文件> --repo farion1231/cc-switch` 校验来源。Windows 的 MSI 与便携版 exe 另有 Authenticode 签名，macOS 版本使用 Developer ID 签名并经过公证。
