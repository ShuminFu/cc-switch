# REL-04: Authenticode-sign one file and verify the signature.
#
# Tauri calls this as `bundle.windows.signCommand` for the app binary and the
# MSI (the release workflow passes that config only when signing secrets are
# present); the workflow also calls it directly for anything left unsigned.
#
#   pwsh -NoProfile -File scripts/release-tools/windows-sign.ps1 <file>
#
# Mode, from the environment (set by the "Configure Windows code signing"
# step in .github/workflows/release.yml):
#   WINDOWS_SIGN_MODE=certificate  an OV/EV PFX already imported into
#                                  Cert:\CurrentUser\My; WINDOWS_CERTIFICATE_THUMBPRINT
#   WINDOWS_SIGN_MODE=azure        Azure Artifact Signing (formerly Trusted Signing)
#                                  via artifact-signing-cli;
#                                  AZURE_TENANT_ID / AZURE_CLIENT_ID / AZURE_CLIENT_SECRET,
#                                  AZURE_SIGNING_ENDPOINT, AZURE_SIGNING_ACCOUNT,
#                                  AZURE_CERTIFICATE_PROFILE
# Optional: WINDOWS_TIMESTAMP_URL (default http://timestamp.digicert.com).
#
# Exits non-zero when signing fails or the result does not verify.
param(
  [Parameter(Mandatory = $true, Position = 0)]
  [string]$Path
)

$ErrorActionPreference = 'Stop'

function Find-SignTool {
  $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  $kits = 'C:\Program Files (x86)\Windows Kits\10\bin'
  $hostArch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
  $found = Get-ChildItem -Path $kits -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^10\.' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName "$hostArch\signtool.exe" } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1
  if (-not $found) { throw "signtool.exe not found under $kits" }
  return $found
}

if (-not (Test-Path -LiteralPath $Path)) { throw "file to sign not found: $Path" }
$signtool = Find-SignTool
$timestamp = if ($env:WINDOWS_TIMESTAMP_URL) { $env:WINDOWS_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }

switch ($env:WINDOWS_SIGN_MODE) {
  'certificate' {
    if (-not $env:WINDOWS_CERTIFICATE_THUMBPRINT) { throw 'WINDOWS_CERTIFICATE_THUMBPRINT is not set' }
    & $signtool sign /sha1 $env:WINDOWS_CERTIFICATE_THUMBPRINT /s My `
      /fd SHA256 /tr $timestamp /td SHA256 /d 'CC Switch' $Path
    if ($LASTEXITCODE -ne 0) { throw "signtool sign failed ($LASTEXITCODE) for $Path" }
  }
  'azure' {
    foreach ($name in 'AZURE_SIGNING_ENDPOINT', 'AZURE_SIGNING_ACCOUNT', 'AZURE_CERTIFICATE_PROFILE') {
      if (-not [Environment]::GetEnvironmentVariable($name)) { throw "$name is not set" }
    }
    $env:SIGNTOOL_PATH = $signtool
    & artifact-signing-cli -e $env:AZURE_SIGNING_ENDPOINT -a $env:AZURE_SIGNING_ACCOUNT `
      -c $env:AZURE_CERTIFICATE_PROFILE -d 'CC Switch' $Path
    if ($LASTEXITCODE -ne 0) { throw "artifact-signing-cli failed ($LASTEXITCODE) for $Path" }
  }
  default {
    throw "WINDOWS_SIGN_MODE must be 'certificate' or 'azure' (got '$($env:WINDOWS_SIGN_MODE)')"
  }
}

# Verify with the default Authenticode policy (chain to a trusted root,
# timestamped), then double-check through PowerShell.
& $signtool verify /pa /v $Path
if ($LASTEXITCODE -ne 0) { throw "signature on $Path does not verify" }
$sig = Get-AuthenticodeSignature -FilePath $Path
if ($sig.Status -ne 'Valid') { throw "Authenticode status of ${Path}: $($sig.Status) $($sig.StatusMessage)" }
Write-Host "signed and verified: $Path ($($sig.SignerCertificate.Subject))"
