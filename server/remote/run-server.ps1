# Builds the task server and runs it with a settings file, until it is stopped. Used by the
# scheduled task of setup-task.ps1. Logs to remote\data: run.log, build.log, server.log and
# server-errors.log. vm.py reads the connection details it writes there.
param(
    [Parameter(Mandatory = $true)][string]$Settings
)
$ErrorActionPreference = "Stop"

$serverFolder = Split-Path -Parent $PSScriptRoot
$data = Join-Path $PSScriptRoot "data"
New-Item -ItemType Directory -Force $data | Out-Null
# Nobody sees the window of the scheduled task.
Start-Transcript (Join-Path $data "run.log") | Out-Null

$config = Get-Content $Settings -Raw -Encoding UTF8 | ConvertFrom-Json
# paths in the settings file start in its folder
$base = Split-Path -Parent (Resolve-Path $Settings).Path
function Resolve-Setting([string]$path) {
    if ([IO.Path]::IsPathRooted($path)) { return $path }
    return Join-Path $base $path
}
$port = [int](($config.listen -split ":")[-1])
if (-not $port) { throw "The settings file needs `"listen`", e.g. 127.0.0.1:8741" }
$dataFolder = Resolve-Setting $(if ($config.data) { $config.data } else { "rbp-data" })

if ($config.viewer) {
    $installed = Join-Path (Split-Path -Parent (Resolve-Setting $config.batchrvt)) "Scripts\revit_process.py"
    if (-not (Select-String -Path $installed -Pattern "BATCHRVT__REVIT_ARGUMENTS" -Quiet)) {
        throw "This RBP cannot start viewer mode: copy BatchRvtUtil\Scripts\revit_process.py of this repository over its Scripts\revit_process.py."
    }
}

Push-Location $serverFolder
try {
    # through cmd, as PowerShell takes cargo's progress on stderr for errors
    cmd /c "cargo build --release > `"$data\build.log`" 2>&1"
    if ($LASTEXITCODE -ne 0) { throw "The build failed; see build.log." }
} finally { Pop-Location }

$server = Start-Process (Join-Path $serverFolder "target\release\rbp-server.exe") `
    -ArgumentList "--config `"$((Resolve-Path $Settings).Path)`"" -PassThru -NoNewWindow `
    -RedirectStandardOutput (Join-Path $data "server.log") `
    -RedirectStandardError (Join-Path $data "server-errors.log")
try {
    $tokenFile = Join-Path $dataFolder "token"
    foreach ($i in 1..50) {
        Start-Sleep -Milliseconds 200
        if ($server.HasExited) { throw "The server stopped at once; see server-errors.log." }
        if (Test-Path $tokenFile) { break }
    }
    $details = @{ url = "http://127.0.0.1:$port"; token = (Get-Content $tokenFile -Raw).Trim() }
    [IO.File]::WriteAllText((Join-Path $data "vm.json"), ($details | ConvertTo-Json))
    Write-Host "Server running."
    $server.WaitForExit()
} finally {
    if (-not $server.HasExited) { Stop-Process -Id $server.Id -Force }
}
