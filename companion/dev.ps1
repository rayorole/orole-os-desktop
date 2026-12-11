<#
.SYNOPSIS
  Builds the service and starts Companion with its own data.
.DESCRIPTION
  The service goes to companion\target\daemon and the data to the git-ignored profiles\companion-dev folder.
  AI accounts and stored keys belong to the Windows user, so they are shared with an installed app.
.PARAMETER DataDir
  Profile name or relative path under the profiles folder of this checkout, or an absolute folder.
.PARAMETER Release
  Builds the app as it ships.
#>
param([string]$DataDir = "companion-dev", [switch]$Release)
$ErrorActionPreference = "Stop"

$root = Split-Path $PSScriptRoot -Parent
$daemon = Join-Path $PSScriptRoot "target\daemon\orole-daemon.exe"
$previous = @{ OROLE_HOME = $env:OROLE_HOME; COMPANION_DAEMON = $env:COMPANION_DAEMON }
if (-not [System.IO.Path]::IsPathRooted($DataDir)) { $DataDir = Join-Path $root "profiles\$DataDir" }

Push-Location $PSScriptRoot
try {
    $running = Get-Process orole-daemon -ErrorAction Ignore | Where-Object Path -eq $daemon
    if ($running) {
        Write-Host "The service of an earlier start still runs (process $($running.Id -join ', ')), so it is not built again."
        Write-Host "Stop it first to run changed service code. Its terminals and tasks end with it."
    } else {
        go build -C $root -o $daemon ./cmd/daemon
        if ($LASTEXITCODE) { throw "The service could not be built" }
    }

    $env:OROLE_HOME = [System.IO.Path]::GetFullPath($DataDir)
    $env:COMPANION_DAEMON = $daemon
    Write-Host "Starting Companion with data in $env:OROLE_HOME"
    $options = if ($Release) { @("--release") } else { @() }
    cargo run -p companion-app @options
    if ($LASTEXITCODE) { throw "Companion stopped with code $LASTEXITCODE" }
} finally {
    foreach ($name in $previous.Keys) { Set-Item "env:$name" $previous[$name] }
    Pop-Location
}
