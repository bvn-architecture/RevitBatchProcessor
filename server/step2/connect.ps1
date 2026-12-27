# Run on the Windows machine. Prepares the step 2 scripts from a clone of
# SampleCodeRevitBatchProcessor, starts the task server and lets another computer use it.
#
#   powershell -ExecutionPolicy Bypass -File connect.ps1 -Controller user@192.168.0.10 `
#       -SampleRepo C:\repos\SampleCodeRevitBatchProcessor -Model C:\models\small.rvt
#
# Leave the window open while tests run. Ctrl-C disconnects and stops the server.
# Without -Controller it only runs the server, for the scheduled task of ..\remote\setup-task.ps1;
# it then logs to data\run.log, build.log, server.log and server-errors.log.
# Anyone holding the access token on the controller can run scripts in the sample repo.
param(
    [string]$Controller,
    [Parameter(Mandatory = $true)][string]$SampleRepo,
    # exported to NWC and IFC; not saved
    [Parameter(Mandatory = $true)][string]$Model,
    # families to report on (.rfa, without subfolders); default: the sample repo's test families
    [string]$FamilyLibrary,
    [string]$IronPython = "C:\Program Files\IronPython 3.4\ipy.exe",
    [string]$RbpFolder = "$env:LOCALAPPDATA\RevitBatchProcessor",
    [int]$RevitVersion = 2026,
    [int]$Port = 8741,
    [switch]$Licensed
)
$ErrorActionPreference = "Stop"

$serverFolder = Split-Path -Parent $PSScriptRoot
$batchRvt = Join-Path $RbpFolder "BatchRvt.exe"
$data = Join-Path $PSScriptRoot "data"
New-Item -ItemType Directory -Force $data | Out-Null
# Nobody sees the window of the scheduled task.
if (-not $Controller) { Start-Transcript (Join-Path $data "run.log") | Out-Null }

if (-not (Test-Path $batchRvt)) { throw "BatchRvt.exe not found. Pass -RbpFolder <your RBP install folder>." }
if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
$Model = (Resolve-Path $Model).Path
$SampleRepo = (Resolve-Path $SampleRepo).Path
$library = if ($FamilyLibrary) { $FamilyLibrary } else { Join-Path $SampleRepo "test\_rbp_flow\_sampleFiles\FamilyDataOriginal" }
$library = (Resolve-Path $library).Path
$duHast = Join-Path $SampleRepo "src"
$flows = Join-Path $SampleRepo "Samples\Flows"
$reportFlow = Join-Path $flows "TheChain\_00_ReportFamilyData"
foreach ($needed in @((Join-Path $duHast "duHast"), $reportFlow)) {
    if (-not (Test-Path $needed)) { throw "Not found: $needed. Is -SampleRepo the repository folder?" }
}
if (-not $Licensed) {
    $installed = Join-Path $RbpFolder "Scripts\revit_process.py"
    if (-not (Select-String -Path $installed -Pattern "BATCHRVT__REVIT_ARGUMENTS" -Quiet)) {
        throw "Run first-test\run-first-test.ps1 with -UpdateRbp once, so RBP can start viewer mode."
    }
}
$havePython = Test-Path $IronPython
if (-not $havePython) {
    Write-Warning "IronPython not found at $IronPython. The family reports will not be combined."
}

Push-Location $serverFolder
try {
    if ($Controller) {
        cargo build --release
    } else {
        # through cmd, as PowerShell takes cargo's progress on stderr for errors
        cmd /c "cargo build --release > `"$data\build.log`" 2>&1"
    }
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
} finally { Pop-Location }

# The report flow keeps its files in a folder per user.
$userFolder = Join-Path $reportFlow "_Users\$env:USERNAME"
foreach ($name in "_Output", "_Input", "_Analysis\_Current", "_LogMarker") {
    New-Item -ItemType Directory -Force (Join-Path $userFolder $name) | Out-Null
}

# Scripts written for this machine. The sample repo itself is not changed.
$scripts = Join-Path $data "scripts"
$exports = Join-Path $data "exports"
Remove-Item $exports -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $scripts, $exports | Out-Null

# The export sample is set up to run from a Python shell: point it at batch mode.
$export = Get-Content (Join-Path $flows "ModifyExportNWC_IFC.py") -Raw -Encoding UTF8
foreach ($change in @(
        @("DEBUG = True", "DEBUG = False"),
        @("ROOT_PATH = r'C:\temp'", "ROOT_PATH = r'$exports'"))) {
    if (-not $export.Contains($change[0])) { throw "ModifyExportNWC_IFC.py no longer has: $($change[0])" }
    $export = $export.Replace($change[0], $change[1])
}
Set-Content (Join-Path $scripts "export_nwc_ifc.py") $export -Encoding UTF8

# Print what was written, so the controller can check it.
Set-Content (Join-Path $scripts "list_exports.py") -Encoding UTF8 -Value @"
import os, time
from revit_script_util import Output
folder = r'$exports'
for name in os.listdir(folder):
    path = os.path.join(folder, name)
    Output('STEP2-FILE|{}|{}|{}'.format(name, os.path.getsize(path), int(time.time() - os.path.getmtime(path))))
"@
# (_Output, not _Analysis\_Current: the flow only updates that on the first run of a day)
Set-Content (Join-Path $scripts "list_reports.py") -Encoding UTF8 -Value @"
import os, time
folder = r'$userFolder\_Output'
for name in os.listdir(folder):
    path = os.path.join(folder, name)
    if name.endswith('.csv'):
        with open(path) as report:
            rows = len(report.read().splitlines())
        print('STEP2-REPORT|{}|{}|{}'.format(name, rows, int(time.time() - os.path.getmtime(path))))
"@

$arguments = "--batchrvt `"$batchRvt`" --scripts `"$SampleRepo`" --scripts `"$scripts`" --data `"$data`" --listen 127.0.0.1:$Port"
if (-not $Licensed) { $arguments += " --viewer" }
if ($havePython) { $arguments += " --python `"$IronPython`"" }
$window = if ($Controller) {
    @{ WindowStyle = "Minimized" }
} else {
    @{
        NoNewWindow            = $true
        RedirectStandardOutput = Join-Path $data "server.log"
        RedirectStandardError  = Join-Path $data "server-errors.log"
    }
}
$server = Start-Process (Join-Path $serverFolder "target\release\rbp-server.exe") `
    -ArgumentList $arguments -PassThru @window
try {
    $tokenFile = Join-Path $data "token"
    foreach ($i in 1..50) {
        Start-Sleep -Milliseconds 200
        if ($server.HasExited) { throw "The server stopped at once. Is port $Port in use?" }
        if (Test-Path $tokenFile) { break }
    }

    # What the controller needs to know about this machine.
    $details = @{
        url           = "http://127.0.0.1:$Port"
        token         = (Get-Content $tokenFile -Raw).Trim()
        scripts       = $scripts
        model         = $Model
        revit_version = $RevitVersion
        library       = $library
        du_hast       = $duHast
        report_script = Join-Path $reportFlow "_Script"
        have_python   = $havePython
    } | ConvertTo-Json
    $detailsFile = Join-Path $data "vm.json"
    [IO.File]::WriteAllText($detailsFile, $details)

    if ($Controller) {
        Write-Host "Sending connection details, then connecting. You may be asked for a password twice."
        scp $detailsFile "${Controller}:rbp-logs/vm.json"
        if ($LASTEXITCODE -ne 0) { throw "Could not copy to $Controller. Does the rbp-logs folder exist there?" }
        Write-Host "Connected while this window stays open. Press Ctrl-C to stop."
        ssh -N -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -R "${Port}:127.0.0.1:$Port" $Controller
    } else {
        Write-Host "Server running."
        $server.WaitForExit()
    }
} finally {
    if (-not $server.HasExited) { Stop-Process -Id $server.Id -Force }
}
