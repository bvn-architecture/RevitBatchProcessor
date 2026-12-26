# Run on the Windows machine. Starts the task server and lets another computer use it,
# through an SSH connection made from here. The server itself only listens locally.
#
#   powershell -ExecutionPolicy Bypass -File connect.ps1 -Controller user@192.168.0.10 `
#       -Model C:\models\small.rvt -CentralModel C:\models\central-copy.rvt
#
# Leave the window open while tests run. Ctrl-C disconnects and stops the server.
# Anyone holding the access token on the controller can run the scripts in step1\scripts.
# -AllowCommands also lets them run any program; only the "command" test needs it.
param(
    [Parameter(Mandatory = $true)][string]$Controller,
    [Parameter(Mandatory = $true)][string]$Model,
    [string]$CentralModel,
    [string]$RbpFolder = "$env:LOCALAPPDATA\RevitBatchProcessor",
    [int]$RevitVersion = 2026,
    [int]$Port = 8741,
    [switch]$Licensed,
    [switch]$AllowCommands
)
$ErrorActionPreference = "Stop"

$serverFolder = Split-Path -Parent $PSScriptRoot
$batchRvt = Join-Path $RbpFolder "BatchRvt.exe"
$scripts = Join-Path $PSScriptRoot "scripts"
$data = Join-Path $PSScriptRoot "data"

if (-not (Test-Path $batchRvt)) { throw "BatchRvt.exe not found. Pass -RbpFolder <your RBP install folder>." }
if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
$Model = (Resolve-Path $Model).Path
if ($CentralModel) { $CentralModel = (Resolve-Path $CentralModel).Path }
if (-not $Licensed) {
    $installed = Join-Path $RbpFolder "Scripts\revit_process.py"
    if (-not (Select-String -Path $installed -Pattern "BATCHRVT__REVIT_ARGUMENTS" -Quiet)) {
        throw "Run first-test\run-first-test.ps1 with -UpdateRbp once, so RBP can start viewer mode."
    }
}

Push-Location $serverFolder
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
} finally { Pop-Location }

# Copies for the tests which need several files or a folder.
$files = Join-Path $data "files"
$folder = Join-Path $files "folder"
New-Item -ItemType Directory -Force $folder | Out-Null
$copy = Join-Path $files "second.rvt"
Copy-Item $Model $copy -Force
Copy-Item $Model (Join-Path $folder "one.rvt") -Force
Copy-Item $Model (Join-Path $folder "one.0001.rvt") -Force
Remove-Item (Join-Path ([IO.Path]::GetTempPath()) "rbp-step1-fail-once.txt") -ErrorAction SilentlyContinue

$arguments = "--batchrvt `"$batchRvt`" --scripts `"$scripts`" --data `"$data`" --listen 127.0.0.1:$Port"
if (-not $Licensed) { $arguments += " --viewer" }
if ($AllowCommands) { $arguments += " --allow-commands" }
$server = Start-Process (Join-Path $serverFolder "target\release\rbp-server.exe") `
    -ArgumentList $arguments -PassThru -WindowStyle Minimized
try {
    $tokenFile = Join-Path $data "token"
    foreach ($i in 1..50) {
        Start-Sleep -Milliseconds 200
        if ($server.HasExited) { throw "The server stopped at once. Is port $Port in use?" }
        if (Test-Path $tokenFile) { break }
    }

    # What the controller needs to know about this machine.
    $details = @{
        url            = "http://127.0.0.1:$Port"
        token          = (Get-Content $tokenFile -Raw).Trim()
        scripts        = $scripts
        model          = $Model
        second         = $copy
        folder         = $folder
        central        = $CentralModel
        revit_version  = $RevitVersion
        allow_commands = [bool]$AllowCommands
    } | ConvertTo-Json
    $detailsFile = Join-Path $data "vm.json"
    [IO.File]::WriteAllText($detailsFile, $details)

    Write-Host "Sending connection details, then connecting. You may be asked for a password twice."
    scp $detailsFile "${Controller}:rbp-logs/vm.json"
    if ($LASTEXITCODE -ne 0) { throw "Could not copy to $Controller. Does the rbp-logs folder exist there?" }
    Write-Host "Connected while this window stays open. Press Ctrl-C to stop."
    ssh -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -R "${Port}:127.0.0.1:$Port" $Controller
} finally {
    if (-not $server.HasExited) { Stop-Process -Id $server.Id -Force }
}
