# Builds RbpTaskServerSetup-<version>.exe into server\target\installer. Needs Rust and Inno
# Setup 6 (winget install JRSoftware.InnoSetup). The GitHub workflow uses this script too.
param(
    # defaults to the version in Cargo.toml
    [string]$Version
)
$ErrorActionPreference = "Stop"

$server = Split-Path -Parent $PSScriptRoot
if (-not $Version) {
    $toml = Get-Content (Join-Path $server "Cargo.toml") -Raw
    if ($toml -notmatch '(?m)^version\s*=\s*"([^"]+)"') { throw "No version in Cargo.toml" }
    $Version = $Matches[1]
}
# Windows' file version must be numbers only
if ($Version -notmatch '^\d+(\.\d+){0,3}') { throw "Version '$Version' does not start with a number" }
$numeric = $Matches[0]

$iscc = @(
    (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source,
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup compiler not found: winget install JRSoftware.InnoSetup" }

Push-Location $server
try {
    cargo build --release --bin rbp-server
    if ($LASTEXITCODE -ne 0) { throw "The build failed" }
} finally { Pop-Location }

& $iscc "/DAppVersion=$Version" "/DAppNumericVersion=$numeric" (Join-Path $PSScriptRoot "rbp-task-server.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
