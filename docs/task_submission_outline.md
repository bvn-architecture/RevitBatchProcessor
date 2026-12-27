# Projects and tasks: outline

Written 27 December 2026. A proposal: nothing here is built yet.

## Problem

Setting up tasks for each new project takes too long, because project facts (Revit version,
files, output folders) are repeated in every task and script. Also, the only way to give the
server a task is to post JSON to its API: the web page shows and cancels runs, it cannot start
them.

## Aim

Describe a project once. Write a task once, for any project. Start a run by picking both.

## The split

| Belongs to | Holds |
|---|---|
| **Project** | Revit version, source folder, named file sets (models, families), output location, project values such as a view name prefix, and which tasks apply to it |
| **Task** | Scripts, after-scripts, open options, time limits, what to do on failure, and which file sets and values it needs. No project paths |
| **Run** | One task on one project |

A project (one file):

```json
{
  "name": "House",
  "revit_version": 2026,
  "root": "D:\\Projects\\House",
  "files": {
    "models":   { "list": ["01_Revit\\Architecture.rvt"] },
    "families": { "folder": { "path": "Library", "recursive": true } }
  },
  "values": { "view_prefix": "NWC" },
  "tasks": ["export-nwc", "family-report"]
}
```

A task (one file, used by many projects):

```json
{
  "name": "export-nwc",
  "uses_files": "models",
  "needs_values": ["view_prefix"],
  "scripts": ["export_nwc.py"],
  "open": { "worksets": "open_all" }
}
```

Paths in a project are relative to its `root`. A project can give values, but cannot change a
task's scripts or time limits, so there is one place to look for each setting.

## Folders (under discussion)

A script gets its folders from the server and builds on them, instead of holding its own paths.

| Folder | Suggestion |
|---|---|
| Source | The project's `root`. File sets are found under it |
| Output | `<root>\_Output\<task>\<date_time>` for each run, or under a separate `output` folder if the project names one |
| Server's own records | Logs, console output and reports stay in the server's data folder, as now |

The server creates the run's output folder and tells every script, inside Revit and after, through
environment variables: `RBP_PROJECT_ROOT`, `RBP_OUTPUT_FOLDER` and one for each value. A script
which falls back to its own default when they are absent still works in the RBP window:

```python
output = os.environ.get("RBP_OUTPUT_FOLDER", r"C:\temp")
```

## Planned features

### Stage 1: projects and tasks

| # | Feature | What it means |
|---|---|---|
| 1 | Server settings file | RBP folder, script folders, project and task folders, Python and viewer mode, so starting the server no longer depends on the step 2 test setup |
| 2 | Project and task files | Read from their folders. A file with a mistake is listed with the reason, not hidden |
| 3 | Check before starting | A project without a file set or value which the task needs is refused at once, not after Revit has opened |
| 4 | Folders for scripts | The variables above, and a fresh output folder for each run |
| 5 | Run from the page | Pick a project, see its tasks, press Run |
| 6 | Run from another computer | `vm.py <host> projects`, `vm.py <host> run <project> <task>` |
| 7 | Run again | Repeat a run, or only its files which did not succeed |
| 8 | Change the two sample scripts | The export and the family report read their folders from the server |

### Stage 2: later, if wanted

| # | Feature | What it means |
|---|---|---|
| 9 | Preview | Show which files a run would process, without opening Revit |
| 10 | Latest output | A `latest` folder beside the dated ones, replaced after a successful run |
| 11 | Create and edit in the page | Forms instead of writing JSON |

Scheduling (step 7 of [the plan](task_server_plan.md)) would start a project and task in the same way.

## Not included

- Scheduling, notifications and Revit session reuse.
- User accounts. The single access token stays.
- Stopping a script from writing outside its output folder.

## Things to watch

- **Scripts need one change each** to be independent of the project. The server cannot redirect a
  path which is written into a script.
- **A project's Revit version** needs that Revit and a matching RBP build on the machine. Only
  2026 has been run so far.

## To decide

| Question | Suggestion |
|---|---|
| Where should project and task files live? | A folder outside this repository, version controlled with your scripts |
| Output inside the source folder, or separate? | Inside by default, separate where the source is shared or read-only |
| What does a real project's output folder structure look like? | An example would settle the output pattern |
