# Task server features

Status of the Rust task server in [`server/`](../server/README.md), as of 26 December 2026.
The server is an addition: the existing RBP GUI and command line stay as they are.

| Status | Meaning |
|---|---|
| **Done** | Built and tested against a fake `BatchRvt`. **Nothing has been run with Revit yet.** |
| **In progress** | Built, but can only be proven on Windows with Revit, or only partly built. |
| **Not started** | No code yet. |

## Tasks and files

| Feature | Status | Notes |
|---|---|---|
| Task description in JSON, with validation | Done | Unknown settings are rejected |
| Files from a fixed list | Done | |
| Files from a folder | Done | `.rvt` and `.rfa`, optionally with subfolders; numbered backups left out |
| Files from a script or program | Done | Over the API only with `--allow-commands` |
| Several scripts per file | Done | The first failure stops the rest for that file |
| Open options: detach or new local, worksets, audit | In progress | Passed to `BatchRvt`, not yet checked with real models |
| Choose the Revit version | In progress | Passed to `BatchRvt`, not yet checked |

## Running and failure handling

| Feature | Status | Notes |
|---|---|---|
| One `BatchRvt` process per file | Done | |
| Wrapper script which records each file's outcome | In progress | Tried with stand-ins, not inside Revit's IronPython |
| Startup, per-file and whole-task time limits | Done | |
| Stop Revit together with `BatchRvt` on timeout or cancel | In progress | The Windows code compiles but has not been run |
| Retries (off by default) | Done | |
| Continue or abort the task after a failure | Done | |
| Cancel a running or queued task | Done | |
| Report saved for each run | Done | |
| Notify on failure (command or webhook) | Not started | |
| Pre- and post-task scripts | Not started | |

## Server

| Feature | Status | Notes |
|---|---|---|
| HTTP API: submit, status, cancel, console | Done | |
| Queue, one task at a time | Done | |
| Keep queue and history across restarts | Done | Stored as files; an interrupted run is not restarted |
| Access token, local connections by default | Done | |
| Run scripts from approved folders only | Done | |
| Parallel Revit sessions with a start delay | Not started | |
| Scheduled and recurring tasks | Not started | |

## Front end

| Feature | Status | Notes |
|---|---|---|
| Running task, current file and script | In progress | The data is tested; the page has not been viewed in a browser |
| Progress bar from script output (`label: 3 of 12`) | In progress | Tested with the fake; live output from Revit not yet checked |
| Console output on request | In progress | As above |
| Queue, recent runs and cancel buttons | In progress | Page not yet viewed in a browser |

## Revit, testing and delivery

| Feature | Status | Notes |
|---|---|---|
| Revit 2026 in viewer mode (no licence) | In progress | `--viewer`; needs the updated `revit_process.py` |
| First test script for Windows | In progress | `server/first-test/`, not yet run |
| Fake `BatchRvt` and automated tests | Done | `cargo test` in `server/` |
| Automated Windows build and tests | Not started | |
| Installer and start at logon | Not started | |
| User documentation | In progress | `server/README.md` |

## Later

| Feature | Status | Notes |
|---|---|---|
| Cloud models (BIM 360 / ACC) | Not started | |
| Dynamo scripts | Not started | |
