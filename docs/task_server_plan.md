# Task server plan

Written 26 December 2026. Feature status is in [task_server_features.md](task_server_features.md).

## Where things stand

Intake, queue, runner, status page and console view are built. One end-to-end run has worked:
Revit 2026.1 in viewer mode, RBP v1.13.0-beta, one central file opened detached.

Step 1, first run (26 December 2026): console, progress, two files, script error, abort, time
limit, cancel, folder, audit and both workset tests passed. Retry failed through a fault in the
test script, and passed once that was fixed. The script file list passed afterwards. New local, restart and
status page checks have not been run.

## Steps

| # | Step | What gets done | Requirements |
|---|---|---|---|
| 1 | Finish testing what is built | See below | Windows VM with more free memory; a small 2026 model, and a copy of a small central model |
| 2 | Run real scripts | See below | A clone of SampleCodeRevitBatchProcessor on the VM, IronPython 3.4, the Navisworks NWC exporter |
| 3 | Failure notification | Alert when a file or task fails | Choice of email, Teams or other webhook, or command; account details kept on the Windows machine |
| 4 | Pre-task scripts | Run steps outside Revit before a task. Post-task (`after`) scripts were built in step 2 | Examples of what they should do |
| 5 | Unattended running | Start the server at logon (scheduled task built, see the server README); install and update guide | The machine it will live on, an account which stays logged in, a clean set of add-ins |
| 6 | Windows build and tests | Build and test automatically | GitHub Actions enabled on the fork |
| 7 | Scheduling | Timed and recurring tasks | Which schedules are needed; what happens to a run missed while the machine was off |
| 8 | Parallel sessions (optional) | Several Revit instances, started with a delay | Enough memory, a licence position which allows it, how many |

## Later

| Feature | Requirements |
|---|---|
| CPython scripts | The libraries wanted, a CPython install, a small trial first |
| Cloud models | A licensed, signed-in Revit and access to a test project |
| Dynamo scripts | Dynamo on the machine, a sample graph |

## Open decision

Whether there will be a Revit licence. Without one, scripts are limited to what viewer mode allows.

## Step 1: tests

### Before starting

- Close Revit. The tests check that it closes.
- Keep the machine set up as in [the server's requirements](../server/README.md#requirements-on-the-revit-machine).
- Use a small model saved in Revit 2026. It is not saved by the tests.
- For the workset tests, use a **copy** of a central model.
- The other computer (the controller) needs SSH login turned on and a folder `rbp-logs`.
- Do not click in Revit while a test runs.

### Run

On the Revit machine, from `server\step1`, and leave the window open:

```powershell
powershell -ExecutionPolicy Bypass -File .\connect.ps1 -Controller user@address -Model C:\models\small.rvt -CentralModel C:\models\central-copy.rvt
```

On the controller, from `server/step1`:

```
python3 run_tests.py ~/rbp-logs/vm.json
```

`--only cancel,timeout` repeats some tests only. Results, reports and console output are saved
in `~/rbp-logs/step1`. The `command` test is skipped unless `connect.ps1` has `-AllowCommands`,
which lets the controller run any program on the Revit machine.

### Automatic checks

| Test | Passes when |
|---|---|
| `console` | Two scripts run and both outputs are in the console |
| `progress` | Progress is reported while the script runs |
| `twofiles` | Both files succeed |
| `scripterror` | The error is reported and the next script does not run |
| `abort` | The second file is skipped |
| `retry` | A script which fails once succeeds on the second attempt |
| `timeout` | A script over its limit is stopped and Revit closes |
| `cancel` | A cancelled run stops and Revit closes |
| `folder` | A folder is listed, leaving out the backup file |
| `command` | A program supplies the file list |
| `audit` | A file opens with audit |
| `ws_close_all`, `ws_open_all` | The file opens; the result shows how many worksets are open |
| `newlocal` | A new local is created. This may fail for a copied central or in viewer mode; the message says why |

### Checks by hand

| Check | Passes when |
|---|---|
| Status page shows the task, file, script and progress bar | They match what Revit is doing |
| "Show console" button | Output appears and keeps up with the script |
| "Cancel" button | The task stops and Revit disappears from Task Manager |
| Press Ctrl-C in `connect.ps1` during a run, then start it again | Revit closes; that run shows as interrupted |
| `ws_` results | `close_all` reports 0 open, `open_all` reports all open |

## Step 2: real scripts

Two scripts from SampleCodeRevitBatchProcessor: `ModifyExportNWC_IFC.py`, and the family
report of The Chain (`_00_ReportFamilyData`). The report is the first part of the most
demanding flow there.

| The Chain does | Here |
|---|---|
| `Pre_FileSelectNoUI.py` writes four task lists | `files.folder` lists the library |
| `ReportFamilyData.py`, four Revit sessions, many families each | The same script, one Revit at a time, one per family |
| `settings.py` finds duHast | `python_path` |
| `Post_FamilyData.py` combines the reports | `after` |
| `Pre_MarkerFiles.py` and the log check (`ProcessExceptions`, `SecondProcessFamilies.csv`) | Not run. The run's report lists the families which failed |

One Revit per family is fine for a test but far too slow for a library of thousands. Keeping
a Revit session for many files has to be decided before The Chain can move over (step 8).

### Run

On the Revit machine, clone the sample repository, then from `server\step2`:

```powershell
powershell -ExecutionPolicy Bypass -File .\connect.ps1 -Controller user@address -SampleRepo C:\repos\SampleCodeRevitBatchProcessor -Model C:\models\small.rvt
```

On the controller, from `server/step2`:

```
python3 run_tests.py ~/rbp-logs/vm.json
```

| Test | Passes when |
|---|---|
| `export` | At least one non-empty export file is written; the result lists which |
| `family` | Every family succeeds, no data processor reports a failure, and the combined base data report is new |

The model needs 3D views whose names start with `NWCP` or `NWCS` for the view exports.
Autodesk documents IFC export as limited in viewer mode, so some exports may fail there.

### Results, first run (27 December 2026)

Revit 2026 in viewer mode, sample repo branch `net8DuHast`.

| Test | Result |
|---|---|
| `export` | Failed, nothing written. IFC: duHast's exporter settings stop at Revit 2024, and building the error message fails too. NWC: no Navisworks exporter installed, and no `NWCS` views in the model |
| `family` | Server side worked: six families, then the combining step. Data is missing: duHast expects `int` element ids and gets `Int64`, so the category and line pattern reports are empty and shared parameters incomplete |

Each file waited about 60 s after Revit had exited, for processes left behind. The server
now stops them after 5 s if no Revit is running.

The duHast faults (`Int64` ids, the IFC error message) are fixed on branch
`fix-int64-element-ids` of the sample repo; not yet run with Revit.

### Second run (27 December 2026)

With the duHast fix: no `Int64` errors. Combined categories went from 0 to 81 lines, line
patterns from 0 to 80 and shared parameters from 15 to 172. The wait between files fell from
about 62 s to 7 s, and the test from 14 to 11 minutes.

The test still reported a failure, because it read `_Analysis\_Current`. The flow's
`Post_FamilyData.py` only copies there when it can create a new folder for the day, so a
second run on the same day leaves it stale. The test now reads `_Output`.
