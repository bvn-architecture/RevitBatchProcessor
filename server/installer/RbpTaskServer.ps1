# Starts the installed task server and opens its page. The first time it writes the settings,
# server.json in %LOCALAPPDATA%\RbpTaskServer; edit that file to change them.
param(
    # for starting at logon
    [switch]$NoBrowser
)
$ErrorActionPreference = "Stop"

$app = $PSScriptRoot
$dataHome = Join-Path $env:LOCALAPPDATA "RbpTaskServer"
$settings = Join-Path $dataHome "server.json"

function Find-First([string[]]$paths) {
    $paths | Where-Object { Test-Path $_ -PathType Leaf } | Select-Object -First 1
}

function New-Settings {
    $batchrvt = Find-First @(
        "$env:LOCALAPPDATA\RevitBatchProcessor\BatchRvt.exe",
        "$env:ProgramFiles\RevitBatchProcessor\BatchRvt.exe",
        "$env:ProgramFiles\BVN\RevitBatchProcessor\BatchRvt.exe")
    if (-not $batchrvt) { throw "Revit Batch Processor was not found. Install it, then start the server again." }

    $library = ""
    $chosen = Join-Path $dataHome "library.txt"
    if (Test-Path $chosen) { $library = (Get-Content $chosen -Raw -Encoding UTF8).Trim() }
    if (-not $library -or -not (Test-Path $library)) {
        $library = Join-Path $dataHome "library"
        New-Item -ItemType Directory -Force (Join-Path $library "_tasks"), (Join-Path $library "_chains") | Out-Null
    }

    $new = [ordered]@{
        batchrvt = $batchrvt
        viewer   = $false
        listen   = "127.0.0.1:8740"
        # watching needs no token, also from the local network once listen allows it
        open_view = $true
        data     = "data"
        library  = $library
        projects = "projects"
    }
    # for the scripts which run outside Revit
    $python = Find-First @(
        "$env:ProgramFiles\IronPython 3.4\ipy.exe",
        "${env:ProgramFiles(x86)}\IronPython 2.7\ipy.exe")
    if ($python) { $new.python = $python }
    # SampleCodeRevitBatchProcessor keeps duHast three folders above its server library
    $shared = Join-Path $library "..\..\..\src"
    if (Test-Path (Join-Path $shared "duHast")) {
        $new.libraries = @{ "2026" = @((Resolve-Path $shared).Path) }
    }
    New-Item -ItemType Directory -Force (Join-Path $dataHome "projects") | Out-Null
    [IO.File]::WriteAllText($settings, ($new | ConvertTo-Json -Depth 4))
    Write-Host "Wrote $settings"
}

try {
    New-Item -ItemType Directory -Force $dataHome | Out-Null
    if (-not (Test-Path $settings)) { New-Settings }

    $config = Get-Content $settings -Raw -Encoding UTF8 | ConvertFrom-Json
    $port = [int](($config.listen -split ":")[-1])
    $data = if ($config.data) { $config.data } else { "rbp-data" }
    if (-not [IO.Path]::IsPathRooted($data)) { $data = Join-Path $dataHome $data }
    $token = Join-Path $data "token"

    function Test-Port {
        $client = New-Object System.Net.Sockets.TcpClient
        try { $client.Connect("127.0.0.1", $port); return $true }
        catch { return $false }
        finally { $client.Dispose() }
    }
    function Get-Page {
        $address = "http://localhost:$port/"
        if (Test-Path $token) { $address += "#" + (Get-Content $token -Raw).Trim() }
        $address
    }

    if (Test-Port) {
        Write-Host "A server is already listening on port $port."
        if (-not $NoBrowser) { Start-Process (Get-Page) }
        exit 0
    }

    $server = Start-Process (Join-Path $app "rbp-server.exe") -ArgumentList "--config `"$settings`"" -PassThru -NoNewWindow
    Write-Host "Close this window to stop the server."
    if (-not $NoBrowser) {
        foreach ($i in 1..100) {
            if ($server.HasExited) { break }
            if ((Test-Port) -and (Test-Path $token)) { Start-Process (Get-Page); break }
            Start-Sleep -Milliseconds 250
        }
    }
    $server.WaitForExit()
    if ($server.ExitCode -ne 0) { throw "The server stopped with code $($server.ExitCode)." }
} catch {
    # otherwise the window closes and takes the reason with it
    Write-Host "$_" -ForegroundColor Red
    Write-Host "Settings: $settings"
    if ([Environment]::UserInteractive -and -not $NoBrowser) { Read-Host "Press Enter to close" | Out-Null }
    exit 1
}
