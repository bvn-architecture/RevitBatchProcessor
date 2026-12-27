# Run once on the Windows machine. Registers a scheduled task which starts the task server
# in your desktop session (Revit needs one), so another computer can start and stop it
# with vm.py. You must stay logged on. Run it again to change the settings file.
#
#   powershell -ExecutionPolicy Bypass -File setup-task.ps1 -Settings C:\rbp\server.json
param(
    # see server.example.json
    [Parameter(Mandatory = $true)][string]$Settings,
    # also start the server whenever you log on
    [switch]$AtLogon,
    # let other machines on the local network reach the settings file's port (needs administrator)
    [switch]$Lan,
    [string]$TaskName = "rbp-task-server"
)
$ErrorActionPreference = "Stop"

$Settings = (Resolve-Path $Settings).Path
$run = (Resolve-Path (Join-Path $PSScriptRoot "run-server.ps1")).Path
$arguments = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Minimized -File `"$run`" -Settings `"$Settings`""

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
# the task cmdlets do not heed $ErrorActionPreference
Register-ScheduledTask @task -Force -ErrorAction Stop | Out-Null
Write-Host "Registered the task '$TaskName' for $user."

if ($Lan) {
    $listen = (Get-Content $Settings -Raw -Encoding UTF8 | ConvertFrom-Json).listen
    $port = [int](($listen -split ":")[-1])
    Remove-NetFirewallRule -DisplayName $TaskName -ErrorAction SilentlyContinue
    New-NetFirewallRule -DisplayName $TaskName -Direction Inbound -Action Allow -Protocol TCP `
        -LocalPort $port -RemoteAddress LocalSubnet -Profile Private, Domain -ErrorAction Stop | Out-Null
    Write-Host "Opened port $port to the local subnet, on private and domain networks."
    Get-NetConnectionProfile | ForEach-Object { Write-Host "Network '$($_.Name)' is $($_.NetworkCategory)." }
}
