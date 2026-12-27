# Projects and tasks: outline

Written 27 December 2026. Stage 1 (features 1 to 11) is built, and both sample tasks have run with Revit; see
[the features](task_server_features.md) and [the server README](../server/README.md).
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

A project (one file, named after the project):

```json
{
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

A task (one file, named after the task, used by many projects):

```json
{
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
| Where | `Samples\Flows\Server` in SampleCodeRevitBatchProcessor, set once in the server settings. A fix needs no rebuild of the server |
| How tasks name scripts | Relative to the library: `export_nwc/export_nwc.py` |
| A version of its own | Only where needed: `export_nwc/2027/export_nwc.py` is used for Revit 2027, otherwise `export_nwc/export_nwc.py` |
| Shared libraries (duHast) | The server settings name one folder per Revit version. Tasks and projects do not mention it |
| Updating | `vm.py up` pulls the library as well as the server |
| Each run | Copies the task's script folder and runs the copy, noting the library's git commit. A fix applies from the next run, and what ran is on record |

A project must state its Revit version, so that the server can choose before starting.

A bad fix reaches every project at once. Git rolls it back; pinning a project to an older
version is left until it is needed.

## Network access, API and MCP

| Point | Suggestion |
|---|---|
| Watching | Any machine on the local network opens the web page, with no login: status, queue, history and console output |
| Starting and cancelling | Still needs the access token, entered once in the browser. Without it, anyone on the network could run scripts which change models |
| Local network only | The server refuses addresses outside it, and the Windows Firewall rule allows the local subnet only. No port forwarding on the router |
| Requests from web pages | The server checks the address a browser used to reach it, so another web site cannot read it through a visitor's browser |
| API | The HTTP API which exists now, with projects and tasks added |
| MCP | The same abilities for AI assistants: list projects and tasks, read status and console output, and with the token, start and cancel runs |

There is no encryption, so the token and everything shown can be read by someone watching the
network. A Revit machine which is a virtual machine needs bridged networking to be reached.

## File lists from scripts

Besides a fixed list and a folder, a file set can be built by a script in the library. It runs
outside Revit before the task and hands its list to the server:

```json
"families": { "script": "family_report/select_families.py" }
```

```python
import rbp

rbp.set_files(paths)
```

A script returns one list. It does not split it for several Revit instances: the server shares
the files out.

## Chains

The Chain is to be rewritten for the server. A chain is a list of tasks run in order on one
project:

| Point | Behaviour |
|---|---|
| Passing results on | A task reads an earlier task's output folder with `rbp.output_of("family-report")` |
| A task fails | The chain stops, as the later tasks would work on incomplete data |
| Nothing to process | The task is skipped and the chain carries on |
| Choosing steps | Tasks can be switched off when starting the chain |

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
| 10 | File lists from scripts | The third kind of file set |
| 11 | Watch from the network | The web page and read-only API, open on the local network |

### Stage 2: what The Chain needs, then the rest

| # | Feature | What it means |
|---|---|---|
| 12 | Chains | Tasks in sequence, passing results on |
| 13 | Parallel Revit instances | Each takes the next file from a shared queue, started some time apart |
| 14 | Reuse a Revit session | Several files per Revit start, for large family libraries |
| 15 | MCP server | For AI assistants |
| 16 | Preview | Show which files a run would process, without opening Revit |
| 17 | Create and edit in the page | Forms instead of writing JSON |

**Live session (next after 12 and 13, before 14 to 17).** Revit opens one model and keeps it
open while scripts are sent to it, so that trying a change to a script takes seconds instead of a
model opening each time. Open points: whether changes a test makes to the model are rolled back,
reloading edited scripts and libraries, and whether the model must be looked at in Revit between
tests. To be outlined before it is built.

Scheduling (step 7 of [the plan](task_server_plan.md)) would start a project and task in the same way.

## Not included

- Scheduling and notifications.
- User accounts. A single access token protects starting and cancelling.
- Access from outside the local network.
- Serving results at a fixed location for other tools to read.
- Stopping a script from writing outside its output folder.

## Things to watch

- **Each script needs one change** to run here. The server cannot redirect a path which is
  written into a script.
- **Scripts which find folders from their own location**, such as the family report, must use
  `rbp` instead, as they run from a copy.

## To decide

| Question | Suggestion |
|---|---|
| Where should project and task files live? | Task files in the script library. Project files outside it, as the repository is public and they name real projects |
| Output inside the source folder, or separate? | Inside by default, separate where the source is shared or read-only |
| What does a real project's output folder structure look like? | An example would settle the output pattern |
