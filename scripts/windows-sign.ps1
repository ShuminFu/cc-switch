<#
.SYNOPSIS
  Sign one Windows file with Azure Artifact Signing (formerly Trusted
  Signing) through signtool and the Azure code signing dlib (CCS-802).

.DESCRIPTION
  Used as Tauri's `bundle.windows.signCommand` by the release workflow, so
  the app executable and the MSI are signed while they are bundled. Tauri
  calls it once per file (`%1`).

  Required environment (set by .github/workflows/release.yml from the
  repository secrets / variables documented in RELEASING.md):
    AZURE_TENANT_ID, AZURE_CLIENT_ID, AZURE_CLIENT_SECRET  service principal
    AZURE_SIGNING_ENDPOINT   e.g. https://eus.codesigning.azure.net
    AZURE_SIGNING_ACCOUNT    Artifact Signing account name
    AZURE_SIGNING_PROFILE    certificate profile name

  The dlib authenticates with these variables (EnvironmentCredential), so no
  Azure CLI login is needed.
#>
param(
  [Parameter(Mandatory = $true, Position = 0)]
  [string]$File
)

$ErrorActionPreference = 'Stop'

foreach ($name in 'AZURE_TENANT_ID', 'AZURE_CLIENT_ID', 'AZURE_CLIENT_SECRET',
  'AZURE_SIGNING_ENDPOINT', 'AZURE_SIGNING_ACCOUNT', 'AZURE_SIGNING_PROFILE') {
  if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($name))) {
    throw "windows-sign: $name is not set"
  }
}
if (-not (Test-Path -LiteralPath $File)) {
  throw "windows-sign: $File does not exist"
}

# Pinned signing client: version and SHA-256 of the package (CCS-921); the
# dlib's own Microsoft signature is checked below as well.
$clientVersion = '1.0.128'
$clientSha256 = '74bd7d27e6ce1051409c38d9b46bc8df0400ecd643d51ffbf2ac00869061e40b'
$tempRoot = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$cache = Join-Path $tempRoot "artifact-signing-client-$clientVersion"
# The x64 dlib + x64 signtool also run on Windows ARM64 (emulation).
$dlib = Join-Path $cache 'bin\x64\Azure.CodeSigning.Dlib.dll'

if (-not (Test-Path -LiteralPath $dlib)) {
  New-Item -ItemType Directory -Force -Path $cache | Out-Null
  $pkg = Join-Path $tempRoot "artifact-signing-client-$clientVersion.zip"
  Invoke-WebRequest -UseBasicParsing -OutFile $pkg `
    -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.artifactsigning.client/$clientVersion/microsoft.artifactsigning.client.$clientVersion.nupkg"
  $actual = (Get-FileHash -LiteralPath $pkg -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($actual -ne $clientSha256) {
    Remove-Item -LiteralPath $pkg -Force
    throw "windows-sign: Microsoft.ArtifactSigning.Client $clientVersion has SHA-256 $actual, expected $clientSha256"
  }
  Expand-Archive -LiteralPath $pkg -DestinationPath $cache -Force
  if (-not (Test-Path -LiteralPath $dlib)) {
    throw "windows-sign: $dlib not found in Microsoft.ArtifactSigning.Client $clientVersion"
  }
}
$dlibSignature = Get-AuthenticodeSignature -LiteralPath $dlib
if ($dlibSignature.Status -ne 'Valid' -or
  $dlibSignature.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
  throw "windows-sign: $dlib is not signed by Microsoft ($($dlibSignature.Status))"
}

$metadata = Join-Path $cache 'metadata.json'
@{
  Endpoint               = $env:AZURE_SIGNING_ENDPOINT
  CodeSigningAccountName = $env:AZURE_SIGNING_ACCOUNT
  CertificateProfileName = $env:AZURE_SIGNING_PROFILE
} | ConvertTo-Json | Set-Content -LiteralPath $metadata -Encoding utf8

$signtool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe' -ErrorAction SilentlyContinue |
  Where-Object { $_.Directory.Parent.Name -match '^\d+(\.\d+){3}$' } |
  Sort-Object { [version]($_.Directory.Parent.Name) } -Descending |
  Select-Object -First 1
if ($null -eq $signtool) {
  throw 'windows-sign: signtool.exe (Windows 10/11 SDK, x64) not found'
}

Write-Host "windows-sign: signing $File"
& $signtool.FullName sign /v /fd SHA256 /tr 'http://timestamp.acs.microsoft.com' /td SHA256 `
  /d 'CC Switch' /dlib $dlib /dmdf $metadata $File
if ($LASTEXITCODE -ne 0) {
  throw "windows-sign: signtool failed with exit code $LASTEXITCODE for $File"
}
