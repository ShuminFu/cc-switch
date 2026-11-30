<#
.SYNOPSIS
  CC Switch commands for PowerToys Run / Command Palette and the Start menu (PL-04).

.DESCRIPTION
  Run with PowerToys Run's Shell plugin (prefix ">"), e.g.:
    > pwsh -File %USERPROFILE%\cc-switch\cc-switch.ps1 switch claude "My Provider"
    > pwsh -File %USERPROFILE%\cc-switch\cc-switch.ps1 pick
  "pick" shows the providers of every app in a list and switches to the
  selected one. Needs cc-switch-cli.exe on PATH (or CC_SWITCH_CLI).

.EXAMPLE
  cc-switch.ps1 switch codex "Local Ollama"
  cc-switch.ps1 project "Client X" codex
  cc-switch.ps1 status
#>
param(
    [Parameter(Position = 0)][ValidateSet('pick', 'switch', 'project', 'status', 'list')]
    [string]$Command = 'pick',
    [Parameter(Position = 1)][string]$Target,
    [Parameter(Position = 2)][string]$Name
)

$ErrorActionPreference = 'Stop'
$cli = if ($env:CC_SWITCH_CLI) { $env:CC_SWITCH_CLI } else { 'cc-switch-cli' }

function Show-Result([string]$Text) {
    # PowerToys Run closes the console right away; keep it readable.
    Write-Host $Text
    if ($Host.Name -eq 'ConsoleHost' -and -not $env:CC_SWITCH_NO_PAUSE) { Start-Sleep -Seconds 2 }
}

switch ($Command) {
    'switch' {
        Show-Result ((& $cli switch $Target $Name --yes 2>&1) -join "`n")
    }
    'project' {
        $scope = if ($Name) { $Name } else { 'claude' }
        Show-Result ((& $cli profile activate $Target --scope $scope --yes 2>&1) -join "`n")
    }
    'status' {
        Show-Result (((& $cli usage today 2>&1) + (& $cli proxy status 2>&1)) -join "`n")
    }
    'list' {
        & $cli list
    }
    'pick' {
        $groups = (& $cli --json list) | ConvertFrom-Json
        $rows = foreach ($g in $groups) {
            foreach ($p in $g.providers) {
                [pscustomobject]@{ App = $g.app; Provider = $p.name; Current = [bool]$p.current; Id = $p.id }
            }
        }
        if (Get-Command Out-GridView -ErrorAction SilentlyContinue) {
            $choice = $rows | Out-GridView -Title 'CC Switch: switch provider' -OutputMode Single
        } else {
            $i = 0
            $rows | ForEach-Object { '{0,3}  {1,-14} {2}{3}' -f ($i++), $_.App, $_.Provider, $(if ($_.Current) { '  *' } else { '' }) }
            $n = Read-Host 'Number'
            $choice = if ($n -match '^\d+$') { $rows[[int]$n] } else { $null }
        }
        if ($choice) {
            Show-Result ((& $cli switch $choice.App $choice.Id --yes 2>&1) -join "`n")
        }
    }
}
