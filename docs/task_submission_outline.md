# Submitting tasks: outline

Written 27 December 2026. A proposal: nothing here is built yet.

## Problem

The server runs a task well once it has one, but the only way to give it one is to post JSON
to the API. The web page can show and cancel runs, not start them. The only things which submit
tasks today are the test scripts.

## Aim

Write a task once, keep it on the Revit machine, and start it with one click or one command.

## Planned features

### Stage 1: saved tasks

| # | Feature | What it means |
|---|---|---|
| 1 | Task folder | Each task is a `.json` file, in the format the server already reads, in a folder given to the server |
| 2 | Task list | The web page lists them by name. A file with a mistake is listed with the reason, not hidden |
| 3 | Run from the page | A button per task, with a confirmation showing its files and scripts |
| 4 | Run from another computer | `vm.py <host> tasks` lists them, `vm.py <host> run <name>` starts one |
| 5 | Run again | A button on a finished run which repeats it |
| 6 | Run failed files again | The same task, with only the files which did not succeed |
| 7 | Server settings file | RBP folder, script folders, task folder, Python and viewer mode in one file on the Revit machine, so starting the server no longer depends on the step 2 test setup |

Feature 7 comes first. The scheduled task currently starts the server through
`step2/connect.ps1`, which is a test script.

### Stage 2: less editing of files

| # | Feature | What it means |
|---|---|---|
| 8 | Preview | Show which files a task would process, without opening Revit |
| 9 | Choose at run time | Change the folder or file list when starting a saved task |
| 10 | Send a task file | `vm.py <host> run my-task.json` submits a file from your own computer |
| 11 | Path names | Short names such as `{duhast}` defined in the settings file, so a task file works on another machine |

### Stage 3: only if wanted

| # | Feature | What it means |
|---|---|---|
| 12 | Create and edit in the page | A form instead of writing JSON |

Scheduling (step 7 of [the plan](task_server_plan.md)) would start these same saved tasks.

## Not included

- Scheduling, notifications and Revit session reuse.
- User accounts. The single access token stays.
- Reading RBP's own settings files. The flows of The Chain would be written as tasks instead.

## Safety

- Starting a saved task only runs what is already on the Revit machine.
- Tasks are still checked as now: scripts must be in the allowed folders, and a program which
  lists files needs `--allow-commands`.
- Features 9, 10 and 12 let whoever holds the token choose which files are processed. They can
  do that through the API already, so this adds convenience, not access.

## To decide

| Question | Suggestion |
|---|---|
| Where should task files live? | A folder outside this repository, ideally version controlled with your scripts |
| Should a task run twice in a row if clicked twice? | Ask first if the same task is already queued or running |
| Is stage 1 enough to start with? | Yes. Use it for a while before choosing from stage 2 |
| Which tasks should be set up first? | The family report and the NWC/IFC export, as both already run |
