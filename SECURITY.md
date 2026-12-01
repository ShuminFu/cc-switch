# Security Policy / 安全策略

## Supported Versions / 支持的版本

Security fixes go into the latest stable release and the current beta. Update to the newest version of your channel to receive them.

安全修复会进入最新稳定版和当前测试版。请更新到所在通道的最新版本以获取修复。

| Version / 版本 | Supported / 是否支持 |
|----------------|---------------------|
| Latest stable release (3.17.x) / 最新稳定版（3.17.x） | ✅ Yes / 是 |
| Latest beta pre-release / 最新测试版 | ✅ Yes, fixed in the next beta / 是，在下一个测试版中修复 |
| Older 3.x releases / 更早的 3.x 版本 | ❌ No, please update / 否，请更新 |
| < 3.0 | ❌ No / 否 |

Each release lists the SHA-256 of every file in `SHA256SUMS` and carries GitHub build-provenance attestations; see [Verify Your Download](./docs/user-manual/en/1-getting-started/1.2-installation.md#verify-your-download) for the commands.

每个版本都在 `SHA256SUMS` 中列出所有文件的 SHA-256，并附带 GitHub 构建来源证明；校验命令见[校验下载文件](./docs/user-manual/zh/1-getting-started/1.2-installation.md#校验下载文件)。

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
