# Starts the task server, submits one test task and opens the front end.
#
#   powershell -ExecutionPolicy Bypass -File run-first-test.ps1 -Model C:\models\test.rvt
#
# Add -UpdateRbp once, to copy the updated revit_process.py into your RBP install.
# Add -Licensed to start Revit normally instead of in viewer mode.
param(
    [Parameter(Mandatory = $true)][string]$Model,
    [int]$RevitVersion = 2026,
    [string]$RbpFolder = "$env:LOCALAPPDATA\RevitBatchProcessor",
    [switch]$UpdateRbp,
    [switch]$Licensed
)
$ErrorActionPreference = "Stop"

$server = Split-Path -Parent $PSScriptRoot
$batchRvt = Join-Path $RbpFolder "BatchRvt.exe"
if (-not (Test-Path $batchRvt)) { throw "BatchRvt.exe not found. Pass -RbpFolder <your RBP install folder>." }
if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "Rust is not installed: https://rustup.rs" }
$Model = (Resolve-Path $Model).Path

# Viewer mode needs the updated script in the RBP install.
$installed = Join-Path $RbpFolder "Scripts\revit_process.py"
if (-not $Licensed -and -not (Select-String -Path $installed -Pattern "BATCHRVT__REVIT_ARGUMENTS" -Quiet)) {
    if (-not $UpdateRbp) {
        throw "Your RBP install cannot start viewer mode yet. Run again with -UpdateRbp (the old file is kept as revit_process.py.bak)."
    }
    Copy-Item $installed "$installed.bak"
    Copy-Item (Join-Path $server "..\BatchRvtUtil\Scripts\revit_process.py") $installed -Force
}

Push-Location $server
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
} finally { Pop-Location }

$data = Join-Path $PSScriptRoot "data"
$arguments = "--batchrvt `"$batchRvt`" --scripts `"$PSScriptRoot`" --data `"$data`""
if (-not $Licensed) { $arguments += " --viewer" }
$process = Start-Process (Join-Path $server "target\release\rbp-server.exe") -ArgumentList $arguments -PassThru

$url = "http://127.0.0.1:8740"
$tokenFile = Join-Path $data "token"
$ready = $false
foreach ($i in 1..50) {
    Start-Sleep -Milliseconds 200
    if ($process.HasExited) { throw "The server stopped at once. Is another one already running on port 8740?" }
    if (Test-Path $tokenFile) {
        $token = (Get-Content $tokenFile -Raw).Trim()
        try {
            Invoke-RestMethod "$url/api/status" -Headers @{ Authorization = "Bearer $token" } | Out-Null
            $ready = $true
            break
        } catch { }
    }
}
if (-not $ready) { throw "The server did not answer." }

$task = @{
    name     = "first-test"
    revit_version = $RevitVersion
    files    = @{ list = @($Model) }
    scripts  = @(Join-Path $PSScriptRoot "progress_demo.py")
    timeouts = @{ startup_s = 600; per_file_s = 900 }
} | ConvertTo-Json -Depth 5
Invoke-RestMethod "$url/api/tasks" -Method Post -ContentType "application/json" -Body $task `
    -Headers @{ Authorization = "Bearer $token" } | Out-Null

Start-Process "$url/#$token"
Write-Host "Task submitted. The server runs in its own window; press Ctrl-C there to stop it."
