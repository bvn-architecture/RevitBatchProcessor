#!/usr/bin/env python3
"""Step 1 tests, run from another computer against the server started by connect.ps1.

    python3 run_tests.py ~/rbp-logs/vm.json [--only console,cancel] [--out results-folder]

Needs only the standard library. Saves results.txt, and each run's report and console.
"""
import argparse
import datetime
import json
import pathlib
import time
import urllib.error
import urllib.request

ACTIVE = ("queued", "running")


class Failed(Exception):
    pass


def check(condition, what):
    if not condition:
        raise Failed(what)


class Server:
    def __init__(self, details):
        self.details = details

    def call(self, path, body=None):
        request = urllib.request.Request(
            self.details["url"] + "/api/" + path,
            data=None if body is None else json.dumps(body).encode(),
            headers={
                "Authorization": "Bearer " + self.details["token"],
                "Content-Type": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                text = response.read().decode()
        except urllib.error.HTTPError as error:
            raise Failed("%s: %s %s" % (path, error.code, error.read().decode()))
        return json.loads(text) if text else None


class Tests:
    def __init__(self, server, out):
        self.server = server
        self.d = server.details
        self.out = out
        self.submitted = []

    # Building blocks

    def submit(self, name, files, scripts, **extra):
        separator = "\\" if "\\" in self.d["scripts"] else "/"
        task = {
            "name": name,
            "files": files,
            "scripts": [self.d["scripts"] + separator + s for s in scripts],
            "revit_version": self.d["revit_version"],
            "timeouts": {"startup_s": 600, "per_file_s": 300},
        }
        task.update(extra)
        run_id = self.server.call("tasks", task)["id"]
        self.submitted.append(run_id)
        return run_id

    def wait(self, run_id, until, seconds=1200):
        end = time.time() + seconds
        while time.time() < end:
            run = self.server.call("runs/" + run_id)
            if until(run):
                return run
            time.sleep(1)
        raise Failed("gave up waiting after %ss" % seconds)

    def finish(self, run_id):
        return self.wait(run_id, lambda r: r["state"] not in ACTIVE)

    def run(self, name, files, scripts, **extra):
        return self.finish(self.submit(name, files, scripts, **extra))

    def console(self, run_id, number=0):
        text, start = "", 0
        while True:
            chunk = self.server.call(
                "runs/%s/files/%s/console?from=%s" % (run_id, number, start)
            )
            if chunk["next"] == start:
                return text
            text, start = text + chunk["text"], chunk["next"]

    def succeeded(self, run):
        detail = "; ".join(
            "%s %s" % (f["state"], f["message"] or "") for f in run["files"]
        )
        check(run["state"] == "succeeded", "run %s: %s %s" % (run["state"], run["message"] or "", detail))
        return run

    def one(self):
        return {"list": [self.d["model"]]}

    def two(self):
        return {"list": [self.d["model"], self.d["second"]]}

    def revit_gone(self):
        for _ in range(90):
            if not self.server.call("host")["revit_processes"]:
                return
            time.sleep(1)
        raise Failed("Revit is still running after 90s")

    # Tests

    def test_console(self):
        run = self.succeeded(self.run("console", self.one(), ["marker.py", "second.py"]))
        text = self.console(run["id"])
        check("STEP1-MARKER" in text, "first script's output is not in the console")
        check("STEP1-SECOND" in text, "second script did not run")

    def test_progress(self):
        run_id = self.submit("progress", self.one(), ["progress.py"])
        seen = []

        def done(run):
            for file in run["files"]:
                progress = (file["activity"] or {}).get("progress")
                if progress:
                    seen.append(progress["current"])
            return run["state"] not in ACTIVE

        self.succeeded(self.wait(run_id, done))
        check(seen, "no progress was reported while running")
        return "%s different values seen" % len(set(seen))

    def test_twofiles(self):
        run = self.succeeded(self.run("twofiles", self.two(), ["marker.py"]))
        check(len(run["files"]) == 2, "expected 2 files")

    def test_scripterror(self):
        run = self.run("scripterror", self.one(), ["fail.py", "second.py"])
        file = run["files"][0]
        check(file["state"] == "script_error", "file " + file["state"])
        check("deliberate" in (file["message"] or ""), "message: %s" % file["message"])
        check("STEP1-SECOND" not in self.console(run["id"]), "the second script ran")

    def test_abort(self):
        run = self.run("abort", self.two(), ["fail.py"], on_failure={"then": "abort_task"})
        check(run["state"] == "aborted", "run " + run["state"])
        check(run["files"][1]["state"] == "skipped", "second file " + run["files"][1]["state"])

    def test_retry(self):
        run = self.succeeded(
            self.run("retry", self.one(), ["fail_once.py"], on_failure={"retries": 1})
        )
        check(run["files"][0]["attempts"] == 2, "attempts: %s" % run["files"][0]["attempts"])

    def test_timeout(self):
        run = self.run(
            "timeout", self.one(), ["sleep.py"], timeouts={"startup_s": 600, "per_file_s": 30}
        )
        check(run["files"][0]["state"] == "timed_out", "file " + run["files"][0]["state"])

    def test_cancel(self):
        run_id = self.submit("cancel", self.one(), ["sleep.py"])
        run = self.wait(
            run_id,
            lambda r: r["state"] not in ACTIVE
            or any((f["activity"] or {}).get("script") for f in r["files"]),
        )
        check(run["state"] == "running", "ended before it could be cancelled: " + run["state"])
        self.server.call("runs/%s/cancel" % run_id, {})
        run = self.finish(run_id)
        check(run["state"] == "cancelled", "run " + run["state"])

    def test_folder(self):
        run = self.succeeded(
            self.run("folder", {"folder": {"path": self.d["folder"]}}, ["marker.py"])
        )
        check(len(run["files"]) == 1, "the backup file was not left out")

    def test_command(self):
        if not self.d["allow_commands"]:
            return "SKIP: connect.ps1 was started without -AllowCommands"
        line = "Write-Output '%s'" % self.d["model"].replace("'", "''")
        source = {"command": {"program": "powershell", "args": ["-NoProfile", "-Command", line]}}
        self.succeeded(self.run("command", source, ["marker.py"]))

    def test_audit(self):
        self.succeeded(self.run("audit", self.one(), ["marker.py"], open={"audit": True}))

    def central_test(self, name, pattern, **options):
        if not self.d["central"]:
            return "SKIP: no central model"
        run = self.succeeded(
            self.run(name, {"list": [self.d["central"]]}, ["worksets.py"], open=options)
        )
        lines = [l for l in self.console(run["id"]).splitlines() if pattern in l]
        check(lines, "the script printed nothing")
        return lines[-1][lines[-1].index(pattern):]

    def test_ws_close_all(self):
        return self.central_test("ws-close-all", "STEP1-WORKSETS", worksets="close_all")

    def test_ws_open_all(self):
        return self.central_test("ws-open-all", "STEP1-WORKSETS", worksets="open_all")

    def test_newlocal(self):
        return self.central_test("newlocal", "Path: ", mode="create_new_local")

    # Running them

    def save(self, run_id):
        folder = self.out / "runs" / run_id
        folder.mkdir(parents=True, exist_ok=True)
        run = self.server.call("runs/" + run_id)
        (folder / "report.json").write_text(json.dumps(run, indent=2))
        for number in range(len(run["files"])):
            (folder / ("console-%s.log" % number)).write_text(self.console(run_id, number))

    def clean_up(self):
        for run_id in self.submitted:
            run = self.server.call("runs/" + run_id)
            if run["state"] in ACTIVE:
                self.server.call("runs/%s/cancel" % run_id, {})
                self.finish(run_id)
            self.save(run_id)
        self.submitted = []


def main(tests_class=Tests, step="step1", names=None):
    names = names or [n[5:] for n in Tests.__dict__ if n.startswith("test_")]
    parser = argparse.ArgumentParser()
    parser.add_argument("details", type=pathlib.Path)
    parser.add_argument("--only", help="comma separated: " + ",".join(names))
    parser.add_argument("--out", type=pathlib.Path)
    args = parser.parse_args()
    chosen = args.only.split(",") if args.only else names
    unknown = set(chosen) - set(names)
    if unknown:
        parser.error("unknown tests: " + ",".join(sorted(unknown)))

    server = Server(json.loads(args.details.read_text(encoding="utf-8-sig")))
    status = server.call("status")
    if status["current"] or status["queued"]:
        raise SystemExit("The server is busy. Wait, or cancel its runs first.")
    if server.call("host")["revit_processes"]:
        raise SystemExit("Revit is already running on the server. Close it first.")

    stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    out = args.out or args.details.parent / step / stamp
    out.mkdir(parents=True, exist_ok=True)
    tests = tests_class(server, out)
    failures = 0
    with open(out / "results.txt", "a") as results:
        for name in chosen:
            start = time.time()
            try:
                note = getattr(tests, "test_" + name)() or ""
                outcome = "SKIP" if note.startswith("SKIP") else "PASS"
                if outcome == "PASS":
                    tests.revit_gone()
            except (Failed, OSError) as error:
                outcome, note = "FAIL", str(error)
                failures += 1
            line = "%s  %-13s %4ds  %s" % (outcome, name, time.time() - start, note)
            print(line, flush=True)
            results.write(line + "\n")
            results.flush()
            tests.clean_up()
            if outcome == "FAIL":
                tests.revit_gone()  # the next test cannot be trusted otherwise
    print("Results in %s" % out)
    raise SystemExit(1 if failures else 0)


if __name__ == "__main__":
    main()
