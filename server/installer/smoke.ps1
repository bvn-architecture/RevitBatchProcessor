# Installs a built installer, starts the server as its shortcut does, asks it for its pages and
# uninstalls it. For the GitHub workflow's throwaway machine: do not run it where the server is
# in use, as it writes to %LOCALAPPDATA%. An empty file stands in for BatchRvt.exe.
param([Parameter(Mandatory = $true)][string]$Setup)
$ErrorActionPreference = "Stop"

$app = Join-Path $env:LOCALAPPDATA "Programs\RbpTaskServer"
$dataHome = Join-Path $env:LOCALAPPDATA "RbpTaskServer"
if (Test-Path $dataHome) { throw "$dataHome exists; not a throwaway machine" }
$rbp = Join-Path $env:LOCALAPPDATA "RevitBatchProcessor"
New-Item -ItemType Directory -Force $rbp | Out-Null
New-Item -ItemType File (Join-Path $rbp "BatchRvt.exe") | Out-Null

# so that the installed server cannot find the helpers of the source it was built from
$source = Join-Path (Split-Path -Parent $PSScriptRoot) "scripts"
Rename-Item $source "scripts.hidden"
try {
    $log = Join-Path $env:TEMP "rbp-setup.log"
    $done = Start-Process $Setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$log`"" -Wait -PassThru
    if ($done.ExitCode -ne 0) {
        if (Test-Path $log) { Get-Content $log | Select-Object -Last 40 }
        throw "Setup ended with $($done.ExitCode)"
    }

    $launcher = Start-Process powershell.exe -PassThru -ArgumentList `
        "-NoProfile -ExecutionPolicy Bypass -File `"$app\RbpTaskServer.ps1`" -NoBrowser"
    $about = $null
    foreach ($i in 1..60) {
        Start-Sleep -Milliseconds 500
        try { $about = Invoke-RestMethod "http://127.0.0.1:8740/api/about"; break } catch {}
        if ($launcher.HasExited) { throw "The launcher ended with $($launcher.ExitCode)" }
    }
    if ($null -eq $about) { throw "The server did not answer" }
    foreach ($page in "/", "/flows", "/app.js") {
        Invoke-WebRequest "http://127.0.0.1:8740$page" -UseBasicParsing | Out-Null
    }
    $token = (Get-Content "$dataHome\data\token" -Raw).Trim()
    Invoke-RestMethod "http://127.0.0.1:8740/api/blocks" -Headers @{ Authorization = "Bearer $token" } | Out-Null

    Get-Process rbp-server | Stop-Process -Force
    $launcher.WaitForExit(15000) | Out-Null
    if (-not $launcher.HasExited) { $launcher.Kill() }

    $gone = Start-Process "$app\unins000.exe" -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES" -Wait -PassThru
    if ($gone.ExitCode -ne 0) { throw "Uninstall ended with $($gone.ExitCode)" }
    Start-Sleep -Seconds 3
    if (Test-Path "$app\rbp-server.exe") { throw "The program was left behind" }
    if (-not (Test-Path "$dataHome\server.json")) { throw "The settings did not survive" }
    Write-Host "Installed, served and uninstalled; settings kept."
} finally {
    Rename-Item (Join-Path (Split-Path -Parent $PSScriptRoot) "scripts.hidden") "scripts"
}
