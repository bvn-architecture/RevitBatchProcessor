# Task server features

Status of the Rust task server in [`server/`](../server/README.md), as of 28 December 2026.
The server is an addition: the existing RBP GUI and command line stay as they are.

| Status | Meaning |
|---|---|
| **Done** | Built and tested against a fake `BatchRvt`, or seen working with Revit where the note says so. |
| **In progress** | Built but not yet proven on Windows with Revit, or only partly built. |
| **Not started** | No code yet. |

Tried with Revit 2026.1 in viewer mode and RBP v1.13.0-beta.

## Tasks and files

| Feature | Status | Notes |
|---|---|---|
| Task description in JSON, with validation | Done | Unknown settings are rejected |
| Files from a fixed list | Done | |
| Files from a folder | Done | `.rvt` and `.rfa`, optionally with subfolders; numbered backups left out (seen with Revit) |
| Files from a script or program | Done | Over the API only with `--allow-commands` (seen with Revit) |
| Several scripts per file | Done | The first failure stops the rest for that file (seen with Revit) |
| Open options: detach or new local, worksets, audit | In progress | Detach, open or close all worksets and audit seen with Revit; new local and last viewed are unchecked |
| Choose the Revit version | In progress | Passed to `BatchRvt`, not yet checked |

## Running and failure handling

| Feature | Status | Notes |
|---|---|---|
| One `BatchRvt` process per file | Done | |
| Wrapper script which records each file's outcome | Done | Success and script error seen with Revit (IronPython 2.7) |
| Startup, per-file and whole-task time limits | Done | Per-file limit seen with Revit |
| Stop Revit together with `BatchRvt` on timeout or cancel | Done | Seen with Revit. Processes left behind are stopped once no Revit is running, or 60 s after `BatchRvt` exits |
| Retries (off by default) | Done | Seen with Revit |
| Continue or abort the task after a failure | Done | Abort seen with Revit |
| Cancel a running or queued task | Done | Running task seen with Revit |
| Report saved for each run | Done | |
| Notify on failure (command or webhook) | Not started | |
| Scripts after a task, outside Revit (`after`) | Done | Family report combining seen with Revit, using IronPython |
| Scripts before a task, outside Revit (`before`) | In progress | Automated tests only, with a stand-in for Python. `after` can be set to run always, with each file's result |
| Extra search folders for scripts (`python_path`) | Done | For shared libraries such as duHast (seen with Revit) |

## Server

| Feature | Status | Notes |
|---|---|---|
| HTTP API: submit, status, cancel, console | Done | All seen with Revit, from another computer |
| Queue, one task at a time | Done | |
| Keep queue and history across restarts | Done | Stored as files; an interrupted run is not restarted |
| Access token, local connections by default | Done | |
| Run scripts from approved folders only | Done | |
| Parallel Revit sessions with a start delay | Done | Set per task or for the server |
| Scheduled and recurring tasks | Not started | |

## Projects and tasks

| Feature | Status | Notes |
|---|---|---|
| Server settings file | Done | Used on Windows |
| Projects and task templates, checked before starting | Done | Two projects run with Revit |
| Script library: Revit version folders, a copy for each run | In progress | Copies seen with Revit; version folders only in automated tests |
| `rbp` module and an output folder per run | Done | Seen with Revit and IronPython |
| File lists from scripts | Done | Seen on Windows |
| Run a project's task from the page or `vm.py` | In progress | `vm.py` seen with Revit; the page button is unchecked on the real server |
| Run again, or only the unsuccessful files | In progress | |
| Watch from the local network without the token | Done | Seen from another machine; refuses outside addresses |
| MCP server | Not started | |
| Chains of tasks | Done | Two step chain run with Revit |
| Several Revit instances on one run | Done | Two seen with Revit on an 8 GB VM |
| Live session: keep a model open and run test scripts against it | Done | Seen with Revit: rollback, keeping changes, reloading edited modules |
| Send scripts to the server for a project | Done | Used from `vm.py` with Revit |
| Reuse a Revit session for several files | Not started | |
| The files listed before a run | Done | Where they are known before running |
| Flow builder: put tasks together on the page, check, save and run | Done | Saved, checked and run on the VM through the API; the page itself only in a simulated browser |
| Flow builder: blocks framed by where their scripts run (in Revit, outside, both) | Done | |
| Gather block: list files for later steps of a flow | Done | Flow run with Revit: gather families, then the report |
| Console in sections: start up, each file, shut down; errors marked; copes with cut off and running logs | Done | Tested on real VM logs and a simulated browser |
| All sample flows as task blocks | In progress | Load on the VM; blocks which save or sync need a licensed Revit |
| Create and edit projects in the page | Done | |
| Make a new block from a script sent to a project | Done | |
| Skill file for agents using the API | Done | |

## Front end

| Feature | Status | Notes |
|---|---|---|
| Running task, current file and script | Done | Seen with Revit |
| Progress bar from script output (`label: 3 of 12`) | Done | Seen with Revit |
| Console output on request | Done | Finished runs seen in a real browser |
| Queue, recent runs and cancel buttons | In progress | Page seen in a browser; cancel not tried from it |
| Recent runs filtered by status, and by day (on, after, before) | Done | |
| Console of file list and `after` scripts on the page | Done | |
| Queue: runs side by side within a limit of Revit instances from the core count | Done | |
| A task more than once in a chain or flow | Done | |
| Front end in React and TypeScript | Done | Source in `server/src-js/`; rules in `task_server_coding_conventions.md` |

## Revit, testing and delivery

| Feature | Status | Notes |
|---|---|---|
| Revit 2026 in viewer mode (no licence) | Done | `--viewer`; needs the updated `revit_process.py` |
| Fake `BatchRvt` and automated tests | Done | `cargo test` in `server/` |
| Automated Windows build and tests | Not started | |
| Start and stop the server from another computer | Done | Scheduled task and `server/remote/`; a run with Revit seen through it |
| Installer | In progress | `server/installer/`, built on GitHub; version 0.1.0 was installed, run with Revit and uninstalled on the VM; the launcher has changed since. The installer does not start the server at logon |
| User documentation | In progress | `server/README.md` |

## Later

| Feature | Status | Notes |
|---|---|---|
| Cloud models in file lists | In progress | Passed to RBP as they are, with a gather block for list files; not run against a cloud model |
| Dynamo scripts | Not started | |
