# Step 1 tests: exercises the task server with real Revit and checks the results.
#
#   powershell -ExecutionPolicy Bypass -File run-step1.ps1 -Model C:\models\small.rvt
#
#   -CentralModel  a COPY of a central model; adds the worksets and new local tests
#   -Only          run some tests only, e.g. -Only cancel,restart
#   -Licensed      start Revit normally instead of in viewer mode
#
# Results are printed and saved to data\results.txt. The models are not saved.
param(
    [Parameter(Mandatory = $true)][string]$Model,
    [string]$CentralModel,
    [string[]]$Only,
    [string]$RbpFolder = "$env:LOCALAPPDATA\RevitBatchProcessor",
    [int]$RevitVersion = 2026,
    [int]$Port = 8741,
    [switch]$Licensed
)
$ErrorActionPreference = "Stop"
# "powershell -File" passes -Only a,b as one string.
if ($Only) { $Only = $Only -split "," }

$serverFolder = Split-Path -Parent $PSScriptRoot
$batchRvt = Join-Path $RbpFolder "BatchRvt.exe"
$scripts = Join-Path $PSScriptRoot "scripts"
$data = Join-Path $PSScriptRoot "data"
$results = Join-Path $data "results.txt"
$url = "http://127.0.0.1:$Port"

if (-not (Test-Path $batchRvt)) { throw "BatchRvt.exe not found. Pass -RbpFolder <your RBP install folder>." }
if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
$Model = (Resolve-Path $Model).Path
if ($CentralModel) { $CentralModel = (Resolve-Path $CentralModel).Path }
if (Get-Process Revit -ErrorAction SilentlyContinue) { throw "Close Revit first: the tests check that it closes." }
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

# A fresh data folder each time, keeping the last one.
if (Test-Path $data) {
    Rename-Item $data ("data-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
}
$files = Join-Path $data "files"
$folder = Join-Path $files "folder"
New-Item -ItemType Directory -Force $folder | Out-Null
$copy = Join-Path $files "second.rvt"
Copy-Item $Model $copy
Copy-Item $Model (Join-Path $folder "one.rvt")
Copy-Item $Model (Join-Path $folder "one.0001.rvt")

function Start-Server {
    $arguments = "--batchrvt `"$batchRvt`" --scripts `"$scripts`" --data `"$data`" --listen 127.0.0.1:$Port --allow-commands"
    if (-not $Licensed) { $arguments += " --viewer" }
    $script:server = Start-Process (Join-Path $serverFolder "target\release\rbp-server.exe") `
        -ArgumentList $arguments -PassThru -WindowStyle Minimized
    foreach ($i in 1..50) {
        Start-Sleep -Milliseconds 200
        if ($script:server.HasExited) { throw "The server stopped at once. Is port $Port in use?" }
        $tokenFile = Join-Path $data "token"
        if (Test-Path $tokenFile) {
            $script:token = (Get-Content $tokenFile -Raw).Trim()
            try { Api "status" | Out-Null; return } catch { }
        }
    }
    throw "The server did not answer."
}

function Api($path, $body) {
    $headers = @{ Authorization = "Bearer $script:token" }
    if ($null -eq $body) {
        return Invoke-RestMethod "$url/api/$path" -Headers $headers
    }
    return Invoke-RestMethod "$url/api/$path" -Method Post -Headers $headers -ContentType "application/json" -Body $body
}

function Submit($name, $fileSource, $scriptNames, $extra) {
    $task = @{
        name          = $name
        files         = $fileSource
        scripts       = @($scriptNames | ForEach-Object { Join-Path $scripts $_ })
        revit_version = $RevitVersion
        timeouts      = @{ startup_s = 600; per_file_s = 300 }
    }
    if ($extra) { foreach ($key in $extra.Keys) { $task[$key] = $extra[$key] } }
    return (Api "tasks" ($task | ConvertTo-Json -Depth 8)).id
}

function Wait-Run($id, [scriptblock]$until, $seconds = 1200) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $run = Api "runs/$id"
        if (& $until $run) { return $run }
        Start-Sleep -Milliseconds 500
    }
    Api "runs/$id/cancel" "" | Out-Null
    throw "gave up waiting after $seconds s"
}

function Finish($id) { return Wait-Run $id { param($r) @("queued", "running") -notcontains $r.state } }

function InScript($id) { return Wait-Run $id { param($r) $r.files.Count -gt 0 -and $r.files[0].activity.script } }

function Console-Of($id, $file = 0) { return (Api "runs/$id/files/$file/console").text }

function Check($condition, $what) { if (-not $condition) { throw $what } }

function Check-RevitGone {
    foreach ($i in 1..60) {
        if (-not (Get-Process Revit -ErrorAction SilentlyContinue)) { return }
        Start-Sleep -Seconds 1
    }
    throw "Revit is still running after 60 s"
}

function Report($line) {
    Write-Host $line
    Add-Content $results $line
}

function Test-Case($name, [scriptblock]$body) {
    if ($Only -and $Only -notcontains $name) { return }
    Write-Host "Running $name ..."
    $start = Get-Date
    try {
        $note = & $body
        Check-RevitGone
        $outcome = "PASS"
    } catch {
        $outcome = "FAIL"
        $note = $_.Exception.Message
    }
    $took = [int]((Get-Date) - $start).TotalSeconds
    Report ("{0}  {1,-12} {2,4}s  {3}" -f $outcome, $name, $took, ($note -join " "))
    # Leave nothing running for the next test.
    try {
        $status = Api "status"
        foreach ($run in @($status.queued) + @($status.current)) {
            if ($run) { Api "runs/$($run.id)/cancel" "" | Out-Null }
        }
    } catch { }
    Get-Process Revit -ErrorAction SilentlyContinue | Stop-Process -Force
}

$one = @{ list = @($Model) }
$two = @{ list = @($Model, $copy) }

Start-Server
Report ("Step 1 tests, " + (Get-Date -Format "yyyy-MM-dd HH:mm"))
Write-Host "Status page: $url/#$script:token"
try {
    Test-Case "console" {
        $run = Finish (Submit "console" $one @("marker.py", "second.py") $null)
        Check ($run.state -eq "succeeded") "run $($run.state): $($run.files[0].message)"
        $text = Console-Of $run.id
        Check ($text -match "STEP1-MARKER") "first script's output is not in the console"
        Check ($text -match "STEP1-SECOND") "second script did not run"
    }
    Test-Case "progress" {
        $id = Submit "progress" $one @("progress.py") $null
        $seen = Wait-Run $id { param($r) $r.files[0].activity.progress -or @("queued", "running") -notcontains $r.state }
        Check $seen.files[0].activity.progress "no progress was reported while running"
        $run = Finish $id
        Check ($run.state -eq "succeeded") "run $($run.state)"
    }
    Test-Case "twofiles" {
        $run = Finish (Submit "twofiles" $two @("marker.py") $null)
        Check ($run.state -eq "succeeded") "run $($run.state): $(($run.files.state) -join ', ')"
        Check ($run.files.Count -eq 2) "expected 2 files"
    }
    Test-Case "scripterror" {
        $run = Finish (Submit "scripterror" $one @("fail.py", "second.py") $null)
        Check ($run.files[0].state -eq "script_error") "file $($run.files[0].state)"
        Check ($run.files[0].message -match "deliberate") "message: $($run.files[0].message)"
        Check ((Console-Of $run.id) -notmatch "STEP1-SECOND") "the second script ran after the failure"
    }
    Test-Case "abort" {
        $run = Finish (Submit "abort" $two @("fail.py") @{ on_failure = @{ then = "abort_task" } })
        Check ($run.state -eq "aborted") "run $($run.state)"
        Check ($run.files[1].state -eq "skipped") "second file $($run.files[1].state)"
    }
    Test-Case "retry" {
        Remove-Item (Join-Path ([IO.Path]::GetTempPath()) "rbp-step1-fail-once.txt") -ErrorAction SilentlyContinue
        $run = Finish (Submit "retry" $one @("fail_once.py") @{ on_failure = @{ retries = 1 } })
        Check ($run.state -eq "succeeded") "run $($run.state): $($run.files[0].message)"
        Check ($run.files[0].attempts -eq 2) "attempts: $($run.files[0].attempts)"
    }
    Test-Case "timeout" {
        $run = Finish (Submit "timeout" $one @("sleep.py") @{ timeouts = @{ startup_s = 600; per_file_s = 30 } })
        Check ($run.files[0].state -eq "timed_out") "file $($run.files[0].state)"
    }
    Test-Case "cancel" {
        $id = Submit "cancel" $one @("sleep.py") $null
        InScript $id | Out-Null
        Api "runs/$id/cancel" "" | Out-Null
        $run = Finish $id
        Check ($run.state -eq "cancelled") "run $($run.state)"
    }
    Test-Case "folder" {
        $run = Finish (Submit "folder" @{ folder = @{ path = $folder } } @("marker.py") $null)
        Check ($run.state -eq "succeeded") "run $($run.state)"
        Check ($run.files.Count -eq 1) "expected the backup file to be left out, got $($run.files.Count) files"
    }
    Test-Case "command" {
        $print = "Write-Output '" + $Model.Replace("'", "''") + "'"
        $source = @{ command = @{ program = "powershell"; args = @("-NoProfile", "-Command", $print) } }
        $run = Finish (Submit "command" $source @("marker.py") $null)
        Check ($run.state -eq "succeeded") "run $($run.state): $($run.message)"
    }
    Test-Case "audit" {
        $run = Finish (Submit "audit" $one @("marker.py") @{ open = @{ audit = $true } })
        Check ($run.state -eq "succeeded") "run $($run.state): $($run.files[0].message)"
    }
    Test-Case "restart" {
        $first = Submit "restart-running" $one @("sleep.py") $null
        $second = Submit "restart-queued" $one @("sleep.py") $null
        InScript $first | Out-Null
        Stop-Process -Id $script:server.Id -Force
        Check-RevitGone
        Start-Server
        $run = Api "runs/$first"
        Check ($run.state -eq "interrupted") "the running task is $($run.state)"
        $queued = Api "runs/$second"
        Check (@("queued", "running") -contains $queued.state) "the queued task is $($queued.state)"
        Api "runs/$second/cancel" "" | Out-Null
        Finish $second | Out-Null
    }
    if ($CentralModel) {
        $central = @{ list = @($CentralModel) }
        foreach ($mode in "close_all", "open_all") {
            Test-Case "ws-$mode" {
                $run = Finish (Submit "ws-$mode" $central @("worksets.py") @{ open = @{ worksets = $mode } })
                Check ($run.state -eq "succeeded") "run $($run.state): $($run.files[0].message)"
                [regex]::Match((Console-Of $run.id), "STEP1-WORKSETS[^\r\n]*").Value
            }
        }
        Test-Case "newlocal" {
            $run = Finish (Submit "newlocal" $central @("worksets.py") @{ open = @{ mode = "create_new_local" } })
            Check ($run.state -eq "succeeded") "run $($run.state): $($run.files[0].message)"
            [regex]::Match((Console-Of $run.id), "Path: [^\r\n]*").Value
        }
    } else {
        Report "SKIP  worksets and new local: no -CentralModel given"
    }
} finally {
    if ($script:server -and -not $script:server.HasExited) { Stop-Process -Id $script:server.Id -Force }
}
Write-Host "Done. Results: $results"
