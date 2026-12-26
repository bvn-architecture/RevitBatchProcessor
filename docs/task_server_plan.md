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
| 2 | Run real scripts | Run them through the server and add progress lines | One or two typical scripts, a test model, the expected results. A licensed Revit if they save, sync or use exports which viewer mode blocks |
| 3 | Failure notification | Alert when a file or task fails | Choice of email, Teams or other webhook, or command; account details kept on the Windows machine |
| 4 | Pre- and post-task scripts | Run steps outside Revit, before and after a task | Examples of what they should do, and the language |
| 5 | Unattended running | Start the server at logon; install and update guide | The machine it will live on, an account which stays logged in, a clean set of add-ins |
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
