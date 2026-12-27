# RBP task server

Runs Revit Batch Processor tasks, one `BatchRvt.exe` process per Revit file.
The existing GUI and command line are unaffected.

**Status:** early. One end-to-end run has worked: Revit 2026.1 in viewer mode with RBP v1.13.0-beta.

## Requirements on the Revit machine

- An RBP release which matches Revit's .NET version. v1.13.1-beta is built for .NET 10
  (Revit 2025.5 or 2026.5 and later); for earlier updates use v1.13.0-beta.
  A mismatch shows as *External Tool Failure* for `BatchRvtAddin`.
- One copy of the RBP add-in: not both a per-user and an all-users install.
- As few other add-ins as possible, especially Python ones. In testing, scripts failed with a
  syntax error in `encodings\__init__.py` until RevitPythonShell was turned off.

## First test (Windows)

With RBP and [Rust](https://rustup.rs) installed, from this folder:

```
powershell -ExecutionPolicy Bypass -File first-test\run-first-test.ps1 -Model C:\models\test.rvt -UpdateRbp
```

It builds the server, starts it, submits `progress_demo.py` for your model and opens the front end.
`-UpdateRbp` copies the updated `revit_process.py` into the RBP install, keeping a `.bak`.
It is only needed for viewer mode. Add `-Licensed` on a machine with a licence.

## Step 1 tests

Checks the server against real Revit, driven from another computer: `step1/connect.ps1` on the
Revit machine, then `step1/run_tests.py` on the other one. See the
[plan](../docs/task_server_plan.md).

## Step 2 tests

Real scripts from SampleCodeRevitBatchProcessor, with `step2/connect.ps1` and
`step2/run_tests.py`. See the [plan](../docs/task_server_plan.md#step-2-real-scripts).

## Starting and stopping from another computer

For a Revit machine reached over SSH (Windows' OpenSSH Server, with a key). On the Revit
machine, once, from `server\remote`:

```
powershell -ExecutionPolicy Bypass -File setup-task.ps1 -SampleRepo <sample repo> -Model <model.rvt>
```

It registers the scheduled task `rbp-task-server`, which starts the server in the logged-on
desktop (`-AtLogon` also starts it at logon). It currently runs the step 2 setup. Then, on the
other computer, from `server/remote`:

```
python3 vm.py user@host up       # pull, build, (re)start, open a tunnel to port 8741
python3 vm.py user@host status
python3 vm.py user@host down
```

`up` and `down` refuse while a task is running, unless given `--force`. You must stay logged on
to the Revit machine.

## Server

```
cargo run --release --bin rbp-server -- --batchrvt "<RBP folder>\BatchRvt.exe" --scripts C:\rbp-scripts --viewer
```

It prints the address of the front end, which includes the access token.
It shows the running task, the current file and script, script progress, the queue, recent runs
and each file's console output.

Only scripts inside a `--scripts` folder can be run. `--allow-commands` enables `files.command`,
which lets anyone holding the token run any program. `--python <ipy.exe>` enables `after`
scripts; they, `scripts` and `python_path` must all be inside a `--scripts` folder. The server listens on `127.0.0.1:8740`
(`--listen` changes it) and keeps its token and runs in `rbp-data` (`--data`).

Revit needs a desktop, so run the server as a logged-in user, not as a Windows service.

### API

Send `Authorization: Bearer <token>`.

| Request | Result |
|---|---|
| `POST /api/tasks` | Queue a task (the format below, with absolute paths) |
| `GET /api/status` | Running, queued and recent runs |
| `GET /api/runs/{id}` | One run |
| `GET /api/host` | How many Revit processes are running (Windows) |
| `POST /api/runs/{id}/cancel` | Cancel it |
| `GET /api/runs/{id}/files/{n}/console?from=` | Console output of file `n`, counting from 0 |
| `GET /api/runs/{id}/after/console?from=` | Output of the `after` scripts |

## Reporting progress from a script

Print a line ending in `label: 3 of 12`. Nothing calls the server.

```python
from revit_script_util import Output
Output("Purging families: 3 of 12")
```

duHast's `ProgressRBPConsole` already prints this form.

C# code cannot write to the console itself, as `Console.WriteLine` inside Revit goes nowhere the
server can see. Pass it the script's output function instead:

```python
MyTools.Purge(doc, System.Action[System.String](Output))
```

```csharp
public static void Purge(Document doc, Action<string> output) =>
    output($"Purging families: {done} of {total}");
```

## Run one task without the server

```
cargo run --release -- task.json --batchrvt "<RBP folder>\BatchRvt.exe" --viewer
```

The report is saved to `runs\run-<time>\report.json`, next to each file's logs.

## Task file

```json
{
  "name": "weekly-audit",
  "files": { "list": ["C:\\models\\a.rvt"] },
  "scripts": ["audit.py"],
  "open": { "mode": "detach", "worksets": "close_all", "audit": false },
  "timeouts": { "startup_s": 900, "per_file_s": 1800, "task_s": 14400, "exit_grace_s": 120 },
  "on_failure": { "retries": 0, "then": "continue" }
}
```

Only `name`, `files` and `scripts` are required. Relative paths are relative to the task file.

`files` is one of:

| Form | Meaning |
|---|---|
| `{"list": [...]}` | These files |
| `{"folder": {"path": "...", "recursive": true}}` | `.rvt` and `.rfa` files, without numbered backups |
| `{"command": {"program": "python", "args": ["list.py"]}}` | A program printing one path per line |

`scripts` are ordinary RBP Python task scripts, run in order on each file.
The first failure stops the rest for that file.

`python_path` lists folders the scripts can import from. `after` lists scripts run once, outside
Revit, when the files are done, with the server's `--python` (their output: `after.log`). They are
skipped if no file succeeded or the run was stopped early, and a failure fails the run.
`timeouts.after_s` limits each one (1800 by default).

`then` is `continue` or `abort_task`. Retries are off by default, because repeating a script
that changes a model can apply the change twice.

## Not supported yet

Dynamo scripts, cloud models, scripts before a task, notifications, parallel sessions, scheduling.

## Test

```
cargo test
```
