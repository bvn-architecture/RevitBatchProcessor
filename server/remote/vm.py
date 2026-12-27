#!/usr/bin/env python3
"""Starts and stops the task server on the Windows machine over SSH.

    python3 vm.py user@host up       pull, (re)start the server, open the tunnel
    python3 vm.py user@host down     stop the server, close the tunnel
    python3 vm.py user@host status
    python3 vm.py user@host projects              list the projects and their tasks
    python3 vm.py user@host run <project> <task>  start one
    python3 vm.py user@host chain <project> <chain> [--skip <task>]

Needs an SSH key for the Windows machine, and its setup-task.ps1 to have been run.
`projects` and `run` use the connection which `up` opened.
`up` leaves the connection details in ~/rbp-logs/vm.json.
"""
import argparse
import base64
import json
import pathlib
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request

TASK = "rbp-task-server"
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


def api(path, post=False, body=None):
    details = json.loads(DETAILS.read_text(encoding="utf-8-sig"))
    request = urllib.request.Request(
        details["url"] + "/api/" + path,
        data=json.dumps(body).encode() if body is not None else b"" if post else None,
        headers={
            "Authorization": "Bearer " + details["token"],
            "Content-Type": "application/json",
        },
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
        "Remove-Item server\\remote\\data\\vm.json -ErrorAction SilentlyContinue\n"
        "Start-ScheduledTask -TaskName %s -ErrorAction Stop" % TASK
    )
    end = time.time() + 900
    while True:
        time.sleep(3)
        state = remote.ps(
            "if (Test-Path server\\remote\\data\\vm.json) { 'ready' }"
            " else { (Get-ScheduledTask -TaskName %s).State }" % TASK
        )
        if state == "ready":
            break
        if state != "Running" or time.time() > end:
            logs = remote.ps(
                "Get-Content server\\remote\\data\\run.log, server\\remote\\data\\build.log,"
                " server\\remote\\data\\server-errors.log -Tail 25 -ErrorAction SilentlyContinue"
            )
            raise SystemExit("The server did not start (task: %s).\n%s" % (state, logs))

    DETAILS.parent.mkdir(exist_ok=True)
    source = "%s:%s/server/remote/data/vm.json" % (remote.host, remote.repo.replace("\\", "/"))
    subprocess.run(["scp", "-q", "-o", "BatchMode=yes", source, str(DETAILS)], check=True)
    DETAILS.chmod(0o600)
    url = json.loads(DETAILS.read_text(encoding="utf-8-sig"))["url"]
    port = urllib.parse.urlsplit(url).port
    subprocess.run(
        ["ssh", "-f", "-N", "-M", "-S", str(SOCKET), "-o", "BatchMode=yes",
         "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=30",
         "-L", "%d:127.0.0.1:%d" % (port, port), remote.host],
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


def projects():
    for project in api("projects"):
        print(project["name"], "" if project["error"] is None else "  ERROR: " + project["error"])
        for task in project["tasks"]:
            note = task["files"] if task["error"] is None else "ERROR: " + task["error"]
            print("    %-20s %s" % (task["name"], note))
        for chain in project["chains"]:
            steps = " > ".join(chain["tasks"])
            note = steps if chain["error"] is None else "ERROR: " + chain["error"]
            print("    %-20s %s" % ("chain " + chain["name"], note))


def run(project, task):
    path = "projects/%s/tasks/%s/run" % (urllib.parse.quote(project), urllib.parse.quote(task))
    try:
        print("Queued run %s" % api(path, post=True)["id"])
    except urllib.error.HTTPError as error:
        raise SystemExit(error.read().decode())


def run_chain(project, chain, skip):
    path = "projects/%s/chains/%s/run" % (urllib.parse.quote(project), urllib.parse.quote(chain))
    try:
        ids = api(path, body={"skip": skip})["ids"]
    except urllib.error.HTTPError as error:
        raise SystemExit(error.read().decode())
    print("Queued %d runs: %s" % (len(ids), ", ".join(ids)))


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("host", help="user@host of the Windows machine")
    parser.add_argument("command", choices=["up", "down", "status", "projects", "run", "chain"])
    parser.add_argument("names", nargs="*", help="for run: project and task; for chain: project and chain")
    parser.add_argument("--skip", action="append", default=[], help="a chain step to leave out")
    parser.add_argument("--repo", default="Documents\\GitHub\\RevitBatchProcessor",
                        help="the repository, relative to the Windows user's folder")
    parser.add_argument("--no-pull", action="store_true")
    parser.add_argument("--force", action="store_true", help="even if a task is running")
    args = parser.parse_args()
    if len(args.names) != (2 if args.command in ("run", "chain") else 0):
        parser.error("run and chain take a project and a name; the other commands take neither")
    # these use the tunnel which `up` opened
    if args.command == "projects":
        return projects()
    if args.command == "run":
        return run(*args.names)
    if args.command == "chain":
        return run_chain(*args.names, args.skip)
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
