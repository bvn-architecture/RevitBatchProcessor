# Run once on the Windows machine. Registers a scheduled task which starts the task server
# in your desktop session (Revit needs one), so another computer can start and stop it
# with vm.py. You must stay logged on. Run it again to change the settings.
#
#   powershell -ExecutionPolicy Bypass -File setup-task.ps1 `
#       -SampleRepo C:\repos\SampleCodeRevitBatchProcessor -Model C:\models\small.rvt
param(
    [Parameter(Mandatory = $true)][string]$SampleRepo,
    [Parameter(Mandatory = $true)][string]$Model,
    [string]$FamilyLibrary,
    [string]$IronPython,
    [string]$RbpFolder,
    [int]$RevitVersion,
    [int]$Port,
    [switch]$Licensed,
    # also start the server whenever you log on
    [switch]$AtLogon,
    [string]$TaskName = "rbp-task-server"
)
$ErrorActionPreference = "Stop"

$connect = (Resolve-Path (Join-Path $PSScriptRoot "..\step2\connect.ps1")).Path
$arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Minimized -File `"$connect`""
# Only what was given is passed on, so connect.ps1 keeps its own defaults.
foreach ($name in "SampleRepo", "Model", "FamilyLibrary", "IronPython", "RbpFolder") {
    if ($PSBoundParameters.ContainsKey($name)) {
        $path = (Resolve-Path $PSBoundParameters[$name]).Path.TrimEnd("\")
        $arguments += " -$name `"$path`""
    }
}
foreach ($name in "RevitVersion", "Port") {
    if ($PSBoundParameters.ContainsKey($name)) { $arguments += " -$name $($PSBoundParameters[$name])" }
}
if ($Licensed) { $arguments += " -Licensed" }

# not $env:USERDOMAIN, which is WORKGROUP in an SSH session and then matches no account
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$task = @{
    TaskName  = $TaskName
    Action    = New-ScheduledTaskAction -Execute "powershell.exe" -Argument $arguments
    # in the logged on user's desktop, without administrator rights
    Principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
    # without these, Windows ends the task after three days, or on battery power
    Settings  = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) `
        -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew
}
if ($AtLogon) { $task.Trigger = New-ScheduledTaskTrigger -AtLogOn -User $user }
Register-ScheduledTask @task -Force -ErrorAction Stop | Out-Null
Write-Host "Registered the task '$TaskName' for $user."
