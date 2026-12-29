#!/usr/bin/env python3
"""Starts and stops the task server on the Windows machine over SSH.

    python3 vm.py user@host up       pull, (re)start the server, open the tunnel
    python3 vm.py user@host down     stop the server, close the tunnel
    python3 vm.py user@host status
    python3 vm.py user@host projects              list the projects and their tasks
    python3 vm.py user@host run <project> <task>  start one
    python3 vm.py user@host chain <project> <chain> [--skip <task>]
    python3 vm.py user@host scripts <project>     scripts sent for a project
    python3 vm.py user@host send <project> <file.py> [--as folder/name.py]
    python3 vm.py user@host session start <project> <file, relative to its root>
    python3 vm.py user@host session run <file.py or name> [--keep]
    python3 vm.py user@host session end

Needs an SSH key for the Windows machine, and its setup-task.ps1 to have been run.
`projects` and `run` use the connection which `up` opened.
`up` leaves the connection details in ~/rbp-logs/vm.json.
"""
import argparse
import base64
import json
import pathlib
import subprocess
import sys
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


def api(path, post=False, body=None, method=None, text=None):
    details = json.loads(DETAILS.read_text(encoding="utf-8-sig"))
    request = urllib.request.Request(
        details["url"] + "/api/" + path,
        data=text if text is not None else json.dumps(body).encode() if body is not None
        else b"" if post else None,
        headers={
            "Authorization": "Bearer " + details["token"],
            "Content-Type": "application/json" if text is None else "text/plain",
        },
        method=method,
    )
    with urllib.request.urlopen(request, timeout=10) as response:
        answer = response.read()
        return json.loads(answer) if answer else None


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
        runs = api("status")["running"]
        running = "running " + ", ".join(run["task"] for run in runs)
        print("server: reachable, " + (running if runs else "idle"))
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


def checked(path, **request):
    """As `api`, ending with the server's reason if it refuses."""
    try:
        return api(path, **request)
    except urllib.error.HTTPError as error:
        raise SystemExit(error.read().decode() or str(error))


def quoted(name):
    return urllib.parse.quote(name, safe="/")


def send(project, file, name=None):
    name = name or pathlib.Path(file).name
    path = "projects/%s/scripts/%s" % (quoted(project), quoted(name))
    checked(path, method="PUT", text=pathlib.Path(file).read_bytes())
    return name


def session_run(script, keep, name=None):
    """Runs a script in the session, printing its output. A local file is sent first."""
    current = checked("session")
    if not current:
        raise SystemExit("There is no session.")
    if pathlib.Path(script).is_file():
        script = send(current["session"]["project"], script, name)
    asked = checked("session/run", body={"script": script, "keep_changes": keep})
    run, number, position = asked["id"], asked["number"], None
    tail, give_up = "", None
    while True:
        report = api("runs/" + run)
        request = report["session"]["requests"][number - 1]
        done = request["state"] not in ("waiting", "running")
        if position is None:
            position = request["console_from"]
        chunk = api("runs/%s/files/0/console?from=%d" % (run, position))
        print(chunk["text"], end="", flush=True)
        position = chunk["next"]
        tail = (tail + chunk["text"])[-4000:]
        if done:
            # the console can arrive after the request is reported as done
            give_up = give_up or time.time() + 20
            ended = "== request %d %s" % (number, request["state"]) in tail
            if not chunk["text"] and (ended or time.time() > give_up):
                break
        time.sleep(1)
    print("%s; output folder %s" % (request["state"], request["output_folder"]))
    if request["state"] != "succeeded":
        sys.exit(1)


def session(args):
    action = args.names[0] if args.names else ""
    if action == "start" and len(args.names) == 3:
        project, file = args.names[1:]
        checked("projects/%s/session" % quoted(project), body={"file": file})
        print("Starting. Revit has to open the model before scripts run.")
    elif action == "run" and len(args.names) == 2:
        session_run(args.names[1], args.keep, args.name)
    elif action == "end" and len(args.names) == 1:
        checked("session/end", post=True)
        print("Ending.")
    else:
        raise SystemExit("session start <project> <file>, session run <script> or session end")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("host", help="user@host of the Windows machine")
    parser.add_argument("command", choices=["up", "down", "status", "projects", "run", "chain",
                                            "scripts", "send", "session"])
    parser.add_argument("names", nargs="*", help="for run: project and task; for chain: project and chain")
    parser.add_argument("--skip", action="append", default=[], help="a chain step to leave out")
    parser.add_argument("--repo", default="Documents\\GitHub\\RevitBatchProcessor",
                        help="the repository, relative to the Windows user's folder")
    parser.add_argument("--no-pull", action="store_true")
    parser.add_argument("--force", action="store_true", help="even if a task is running")
    parser.add_argument("--keep", action="store_true", help="session run: keep the changes")
    parser.add_argument("--as", dest="name", help="the name a sent script gets on the server")
    args = parser.parse_args()
    expected = {"run": 2, "chain": 2, "send": 2, "scripts": 1}.get(args.command, 0)
    if args.command != "session" and len(args.names) != expected:
        parser.error("%s takes %d names" % (args.command, expected))
    if args.command == "session":
        return session(args)
    if args.command == "send":
        return print("Sent as", send(*args.names, args.name))
    if args.command == "scripts":
        return print("\n".join(checked("projects/%s/scripts" % quoted(args.names[0]))))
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
