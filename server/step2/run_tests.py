#!/usr/bin/env python3
"""Step 2 tests: real scripts, run from another computer against step2/connect.ps1.

    python3 run_tests.py ~/rbp-logs/vm.json [--only export,family] [--out results-folder]
"""
import pathlib
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "step1"))
import run_tests as step1  # noqa: E402

check = step1.check


def marked(text, marker):
    """The `marker|name|number|age` lines, as name -> (number, age in seconds)."""
    found = {}
    for line in text.splitlines():
        if marker + "|" in line:
            name, number, age = line[line.index(marker) :].split("|")[1:4]
            found[name] = (int(number), int(age))
    return found


class Tests(step1.Tests):
    def script(self, name):
        return self.d["scripts"] + "\\" + name

    def submit_task(self, name, files, scripts, **extra):
        task = {
            "name": name,
            "files": files,
            "scripts": scripts,
            "python_path": [self.d["du_hast"]],
            "revit_version": self.d["revit_version"],
            "timeouts": {"startup_s": 900, "per_file_s": 900, "after_s": 900},
        }
        task.update(extra)
        run_id = self.server.call("tasks", task)["id"]
        self.submitted.append(run_id)
        return run_id

    def after_console(self, run_id):
        text, start = "", 0
        while True:
            chunk = self.server.call("runs/%s/after/console?from=%s" % (run_id, start))
            if chunk["next"] == start:
                return text
            text, start = text + chunk["text"], chunk["next"]

    def save(self, run_id):
        super().save(run_id)
        (self.out / "runs" / run_id / "after.log").write_text(self.after_console(run_id))

    def test_export(self):
        start = time.time()
        run = self.succeeded(
            self.finish(
                self.submit_task(
                    "export-nwc-ifc",
                    self.one(),
                    [self.script("export_nwc_ifc.py"), self.script("list_exports.py")],
                    open={"worksets": "open_all"},
                )
            )
        )
        text = self.console(run["id"])
        new = [
            "%s (%d bytes)" % (name, size)
            for name, (size, age) in marked(text, "STEP2-FILE").items()
            if age <= time.time() - start and size
        ]
        # the sample reports a failed export in its output, without raising
        said = " ".join(l for l in text.splitlines() if ":: [" in l or "Failed to" in l)
        check(new, "nothing was exported. The script said: %s" % (said or "see the console"))
        status = "the script reports a failure" if ":: [False]" in text else "no failure reported"
        return "%s; %s" % (", ".join(new), status)

    def test_family(self):
        start = time.time()
        extra = {}
        if self.d["have_python"]:
            folder = self.d["report_script"]
            extra["after"] = [folder + "\\Post_FamilyData.py", self.script("list_reports.py")]
        run = self.finish(
            self.submit_task(
                "family-report",
                {"folder": {"path": self.d["library"]}},
                [self.d["report_script"] + "\\ReportFamilyData.py"],
                **extra,
            )
        )
        self.succeeded(run)
        # a data processor which fails only prints it, so the file still succeeds
        flagged = []
        for number, file in enumerate(run["files"]):
            text = self.console(run["id"], number)
            if "status: False" in text or "[EXCEPTION]" in text:
                flagged.append(file["path"].split("\\")[-1])
        check(not flagged, "data is missing from the reports of: " + ", ".join(flagged))
        count = "%d families" % len(run["files"])
        if not self.d["have_python"]:
            return count + "; reports not combined, as there is no IronPython"
        reports = {
            name: rows
            for name, (rows, age) in marked(self.after_console(run["id"]), "STEP2-REPORT").items()
            if age <= time.time() - start
        }
        base = reports.get("FamilyBaseDataCombinedReport.csv", 0)
        check(base > 1, "no new combined base data report; see after.log")
        return count + "; " + ", ".join("%s: %d lines" % r for r in sorted(reports.items()))


if __name__ == "__main__":
    step1.main(Tests, "step2", ["export", "family"])
