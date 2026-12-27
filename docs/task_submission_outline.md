# Projects and tasks: outline

Written 27 December 2026. A proposal: nothing here is built yet.
It supports Revit 2026 onwards only, and assumes scripts are updated to work within the server.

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
  "scripts": ["export_nwc/export_nwc.py"],
  "open": { "worksets": "open_all" }
}
```

Paths in a project are relative to its `root`. A project can give values, but cannot change a
task's scripts or time limits, so there is one place to look for each setting.

## Script library

One folder of scripts, used by every project, so a fix is made once.

| Point | Suggestion |
|---|---|
| Where | Its own private repository beside the server, set once in the server settings. A fix then needs no rebuild, and office scripts stay out of this public fork |
| How tasks name scripts | Relative to the library: `export_nwc/export_nwc.py` |
| A version of its own | Only where needed: `export_nwc/2027/export_nwc.py` is used for Revit 2027, otherwise `export_nwc/export_nwc.py` |
| Shared libraries (duHast) | The server settings name one folder per Revit version. Tasks and projects do not mention it |
| Updating | `vm.py up` pulls the library as well as the server |
| Each run | Copies the task's script folder and runs the copy, noting the library's git commit. A fix applies from the next run, and what ran is on record |

A project must state its Revit version, so that the server can choose before starting.

A bad fix reaches every project at once. Git rolls it back; pinning a project to an older
version is left until it is needed.

## Folders (under discussion)

A script asks the server for its folders and builds on them. It holds no paths of its own.

| Folder | Suggestion |
|---|---|
| Source | The project's `root`. File sets are found under it |
| Output | `<root>\_Output\<task>\<date_time>` for each run, or under a separate `output` folder if the project names one |
| Server's own records | Logs, console output, reports and the script copies stay in the server's data folder |

The server creates the output folder before the run. Scripts, inside Revit and after, read it
from a small module the server provides:

```python
import rbp

ifc_folder = os.path.join(rbp.output_folder, "IFC")
prefix = rbp.value("view_prefix")
```

## Planned features

### Stage 1: projects and tasks

| # | Feature | What it means |
|---|---|---|
| 1 | Server settings file | RBP folder, script library, libraries per Revit version, project and task folders, Python and viewer mode, so starting the server no longer depends on the step 2 test setup |
| 2 | Project and task files | Read from their folders. A file with a mistake is listed with the reason, not hidden |
| 3 | Check before starting | A project without a file set or value which the task needs is refused at once, not after Revit has opened |
| 4 | Script library | Versions by folder, and a copy of the scripts for each run |
| 5 | Project details for scripts | The `rbp` module, and a fresh output folder for each run |
| 6 | Run from the page | Pick a project, see its tasks, press Run |
| 7 | Run from another computer | `vm.py <host> projects`, `vm.py <host> run <project> <task>` |
| 8 | Run again | Repeat a run, or only its files which did not succeed |
| 9 | Move the two sample scripts | The export and the family report go into the library and use `rbp` |

### Stage 2: later, if wanted

| # | Feature | What it means |
|---|---|---|
| 10 | Preview | Show which files a run would process, without opening Revit |
| 11 | Latest output | A `latest` folder beside the dated ones, replaced after a successful run |
| 12 | Create and edit in the page | Forms instead of writing JSON |

Scheduling (step 7 of [the plan](task_server_plan.md)) would start a project and task in the same way.

## Not included

- Scheduling, notifications and Revit session reuse.
- User accounts. The single access token stays.
- Stopping a script from writing outside its output folder.

## Things to watch

- **Each script needs one change** to run here. The server cannot redirect a path which is
  written into a script.
- **Scripts which find folders from their own location**, such as the family report, must use
  `rbp` instead, as they run from a copy.

## To decide

| Question | Suggestion |
|---|---|
| Where should project and task files live? | In the script library repository, in their own folders |
| Output inside the source folder, or separate? | Inside by default, separate where the source is shared or read-only |
| Do tasks need another task's output, as the flows of The Chain do? | If so, the server must tell a task where an earlier one wrote |
| Does anything read results from a fixed location? | If so, add the `latest` folder to stage 1 |
| What does a real project's output folder structure look like? | An example would settle the output pattern |
