# Release signing

The release workflow (`.github/workflows/release.yml`, run on `v*` tags in the
`release` environment) signs artifacts in three independent ways. Each one is
configured with repository or environment secrets; this page lists them.

## Updater signatures (all platforms)

| Secret | Purpose |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Minisign key Tauri uses to write the `.sig` files the in-app updater checks. Required: the workflow fails without it. |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password of that key, if it has one. |

## macOS code signing and notarization

| Secret | Purpose |
| --- | --- |
| `APPLE_CERTIFICATE` | Base64 of the "Developer ID Application" `.p12`. |
| `APPLE_CERTIFICATE_PASSWORD` | Password of the `.p12`. |
| `KEYCHAIN_PASSWORD` | Password for the temporary build keychain. |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | Notarization credentials (app-specific password). |

## Windows Authenticode signing (INFRA-05)

Windows artifacts are signed with
[Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/)
(formerly Azure Trusted Signing) through Tauri's `bundle.windows.signCommand`,
which calls [`artifact-signing-cli`](https://crates.io/crates/artifact-signing-cli)
for the app executable, the bundled binaries and every installer (MSI on x64
and ARM64, NSIS on x64). The CLI archive (`cc-switch-cli.exe`) is signed with the
same tool. The sign command is written to a temporary Tauri config at build
time, so `tauri.windows.conf.json` and local builds are unchanged.

| Secret | Purpose |
| --- | --- |
| `AZURE_TENANT_ID` | Microsoft Entra tenant of the app registration. |
| `AZURE_CLIENT_ID` | App registration (service principal) client ID. |
| `AZURE_CLIENT_SECRET` | Client secret of that app registration. |
| `AZURE_ARTIFACT_SIGNING_ENDPOINT` | Regional endpoint of the signing account, e.g. `https://eus.codesigning.azure.net`. |
| `AZURE_ARTIFACT_SIGNING_ACCOUNT` | Artifact Signing account name. |
| `AZURE_ARTIFACT_SIGNING_CERTIFICATE_PROFILE` | Certificate profile name (Public Trust). |

The service principal needs the **Artifact Signing Certificate Profile Signer**
role (previously "Trusted Signing Certificate Profile Signer") on the
certificate profile.

Behaviour:

- **No secret set** (forks, test tags): signing is skipped with a warning and
  the build is unsigned, as before.
- **Some but not all secrets set**: the Windows jobs fail, so a half-configured
  setup cannot silently ship unsigned installers.
- **All secrets set**: the build is signed, and the
  "Verify Windows Authenticode signatures" step fails the job unless
  `Get-AuthenticodeSignature` reports `Valid` for the MSI, the NSIS installer,
  `cc-switch.exe` (also used for the portable zip) and `cc-switch-cli.exe`.
  Without signing the same step only prints the statuses.

Runner prerequisites (present on the GitHub-hosted `windows-2022` image):
Azure CLI, .NET 8 and the Windows SDK `signtool`. `artifact-signing-cli` is
installed with `cargo install` at a pinned version. The `windows-11-arm`
(ARM64) image has not been tried with signing yet; if it lacks one of these
tools, install it in the "Install Azure Artifact Signing CLI" step.

To check a downloaded release by hand:

```powershell
Get-AuthenticodeSignature .\CC-Switch-v3.x.y-Windows.msi | Format-List Status, SignerCertificate
```
