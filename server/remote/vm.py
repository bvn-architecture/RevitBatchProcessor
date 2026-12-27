#!/usr/bin/env python3
"""Starts and stops the task server on the Windows machine over SSH.

    python3 vm.py user@host up       pull, (re)start the server, open the tunnel
    python3 vm.py user@host down     stop the server, close the tunnel
    python3 vm.py user@host status

Needs an SSH key for the Windows machine, and its setup-task.ps1 to have been run.
`up` leaves the connection details in ~/rbp-logs/vm.json for run_tests.py.
"""
import argparse
import base64
import json
import pathlib
import subprocess
import time
import urllib.request

TASK = "rbp-task-server"
PORT = 8741
HOME = pathlib.Path.home()
DETAILS = HOME / "rbp-logs" / "vm.json"
SOCKET = HOME / ".ssh" / "rbp-tunnel"


class Remote:
    def __init__(self, host, repo):
        self.host = host
        self.repo = repo

    def ps(self, script):
        """Runs PowerShell in the repository folder and returns what it printed."""
        script = (
            "$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'Stop'\n"
            "$repo = Join-Path $env:USERPROFILE '%s'; Set-Location $repo\n%s"
            % (self.repo.replace("'", "''"), script)
        )
        encoded = base64.b64encode(script.encode("utf-16-le")).decode()
        done = subprocess.run(
            ["ssh", "-o", "BatchMode=yes", self.host, "powershell -NoProfile -EncodedCommand " + encoded],
            capture_output=True,
            text=True,
            errors="replace",
        )
        if done.returncode:
            raise SystemExit("On %s: %s" % (self.host, done.stderr.strip() or done.stdout.strip()))
        return done.stdout.strip()

    def busy(self):
        return self.ps("@(Get-Process BatchRvt -ErrorAction SilentlyContinue).Count") != "0"

    def stop(self):
        self.ps(
            "$mine = { Get-Process rbp-server -ErrorAction SilentlyContinue |"
            " Where-Object { $_.Path -like \"$((Resolve-Path $repo).Path)\\*\" } }\n"
            "& $mine | Stop-Process -Force\n"
            "Stop-ScheduledTask -TaskName %s\n"
            "foreach ($i in 1..50) { if (-not (& $mine)) { break }; Start-Sleep -Milliseconds 200 }" % TASK
        )


def close_tunnel(host):
    subprocess.run(["ssh", "-S", str(SOCKET), "-O", "exit", host], capture_output=True)


def api(path):
    details = json.loads(DETAILS.read_text(encoding="utf-8-sig"))
    request = urllib.request.Request(
        details["url"] + "/api/" + path, headers={"Authorization": "Bearer " + details["token"]}
    )
    with urllib.request.urlopen(request, timeout=10) as response:
        return json.load(response)


def up(remote, pull):
    remote.stop()
    close_tunnel(remote.host)
    if pull:
        print("Pulling...")
        remote.ps("git pull --ff-only -q\nif ($LASTEXITCODE -ne 0) { throw 'git pull failed' }")
    print("Starting the server (it is built first)...")
    remote.ps(
        "Remove-Item server\\step2\\data\\vm.json -ErrorAction SilentlyContinue\n"
        "Start-ScheduledTask -TaskName %s -ErrorAction Stop" % TASK
    )
    end = time.time() + 900
    while True:
        time.sleep(3)
        state = remote.ps(
            "if (Test-Path server\\step2\\data\\vm.json) { 'ready' }"
            " else { (Get-ScheduledTask -TaskName %s).State }" % TASK
        )
        if state == "ready":
            break
        if state != "Running" or time.time() > end:
            logs = remote.ps(
                "Get-Content server\\step2\\data\\run.log, server\\step2\\data\\build.log -Tail 25"
                " -ErrorAction SilentlyContinue"
            )
            raise SystemExit("The server did not start (task: %s).\n%s" % (state, logs))

    DETAILS.parent.mkdir(exist_ok=True)
    source = "%s:%s/server/step2/data/vm.json" % (remote.host, remote.repo.replace("\\", "/"))
    subprocess.run(["scp", "-q", "-o", "BatchMode=yes", source, str(DETAILS)], check=True)
    DETAILS.chmod(0o600)
    subprocess.run(
        ["ssh", "-f", "-N", "-M", "-S", str(SOCKET), "-o", "BatchMode=yes",
         "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=30",
         "-L", "%d:127.0.0.1:%d" % (PORT, PORT), remote.host],
        check=True,
    )
    for attempt in range(20):
        try:
            api("status")
            break
        except OSError:
            if attempt == 19:
                raise SystemExit("The tunnel is open but the server does not answer.")
            time.sleep(0.5)
    print("Connected. Connection details are in %s" % DETAILS)


def status(remote):
    print(
        remote.ps(
            "\"task:   $((Get-ScheduledTask -TaskName %s).State)\"\n"
            "foreach ($n in 'rbp-server', 'BatchRvt', 'Revit') {"
            " \"${n}: $(@(Get-Process $n -ErrorAction SilentlyContinue).Count) running\" }\n"
            "\"commit: $(git log --oneline -1)\"" % TASK
        )
    )
    try:
        run = api("status")["current"]
        print("server: reachable, " + ("running " + run["task"] if run else "idle"))
    except (OSError, ValueError):
        print("server: not reachable from here")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("host", help="user@host of the Windows machine")
    parser.add_argument("command", choices=["up", "down", "status"])
    parser.add_argument("--repo", default="Documents\\GitHub\\RevitBatchProcessor",
                        help="the repository, relative to the Windows user's folder")
    parser.add_argument("--no-pull", action="store_true")
    parser.add_argument("--force", action="store_true", help="even if a task is running")
    args = parser.parse_args()
    remote = Remote(args.host, args.repo)
    if args.command == "status":
        return status(remote)
    if remote.busy() and not args.force:
        raise SystemExit("A task is running. Wait, or pass --force to stop it.")
    if args.command == "up":
        return up(remote, not args.no_pull)
    remote.stop()
    close_tunnel(args.host)
    print("Stopped.")


if __name__ == "__main__":
    main()
