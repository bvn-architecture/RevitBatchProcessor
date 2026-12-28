# RBP task server

Runs Revit Batch Processor tasks, one `BatchRvt.exe` process per Revit file.
The existing GUI and command line are unaffected.

**Status:** new. Tried with Revit 2026.1 in viewer mode and RBP v1.13.0-beta. What has and has not been tried is in
[the features list](../docs/task_server_features.md).

## Installing

The installer, `RbpTaskServerSetup-<version>.exe`, installs for the current user without admin rights and needs
Revit Batch Processor on the machine. See [installer/README-INSTALL.txt](installer/README-INSTALL.txt). It is built
by `installer\build.ps1`, and on GitHub by the *Task server installer* workflow: a tag `task-server-<version>`
attaches it to a release. The rest of this file also covers running the server from the source.

## Requirements on the Revit machine

- An RBP release which matches Revit's .NET version. v1.13.1-beta is built for .NET 10
  (Revit 2025.5 or 2026.5 and later); for earlier updates use v1.13.0-beta.
  A mismatch shows as *External Tool Failure* for `BatchRvtAddin`.
- One copy of the RBP add-in: not both a per-user and an all-users install.
- Without a Revit licence, viewer mode (`"viewer": true`) needs an RBP whose `Scripts\revit_process.py` reads
  `BATCHRVT__REVIT_ARGUMENTS`, as this repository's does.
- As few other add-ins as possible, especially Python ones. In testing, scripts failed with a
  syntax error in `encodings\__init__.py` until RevitPythonShell was turned off.

## Projects and tasks

A **project** says what is particular to it; a **task** says what to do and holds no project
paths. A run is one task on one project, started from the web page or with `vm.py run`.

A project is a file in the `projects` folder; its name is the file name:

```json
{
  "revit_version": 2026,
  "root": "D:\\Projects\\House",
  "files": {
    "models": { "list": ["01_Revit\\Architecture.rvt"] },
    "families": { "folder": { "path": "Library", "recursive": true } }
  },
  "values": { "nwc_view_prefix": "NWC" },
  "tasks": ["export-nwc", "family-report"]
}
```

A file set can also be `{ "script": "family_report/select_families.py" }`. Relative paths start
at `root`. Output goes in `<root>\_Output\<task>\<date_time>`, or under `output` if given.

A task is a file in the script library's `_tasks` folder:

```json
{
  "uses_files": "models",
  "needs_values": ["nwc_view_prefix"],
  "scripts": ["export/export_nwc_ifc.py"],
  "after": [],
  "open": { "worksets": "open_all" }
}
```

`scripts`, `after` and file list scripts are relative to the library. `export/2027/x.py` is used
instead of `export/x.py` for Revit 2027. Each run copies the scripts' folders and runs the
copies, and records the library's git commit, so a script can only import from its own folder
and the shared libraries. Scripts get the run's details with `import rbp`:

```python
rbp.output_folder, rbp.project_root, rbp.value("name", default), rbp.set_files(paths)
rbp.output_of("task")
```

**Settings page.** `/settings` edits a project's file or makes a new one, in sections for the
folders, file sets, values, tasks and chains. A file set or value which a chosen task needs and
the project lacks can be added where it is pointed out. Saving needs the token. The file is
rewritten, and the one before is kept as `<name>.json.bak`; if it was changed by someone else
since it was opened, the save is refused. Projects are not deleted or renamed from the page.

## The queue

Runs start oldest first. Several go at once when there is room, with these rules:

- **Room.** `max_instances` Revit instances work at once, over all runs: one less than the
  machine's physical cores if it is not set, and never more than that. A run starts only when
  there is room for all the instances it asks for, and later ones do not get in ahead of it.
- **Project.** Runs of one project never overlap, as a later one may read what an earlier one
  writes, or open the same models. Tasks sent without a project count as one.
- A gathering task needs no Revit. A live session takes one place until it ends.

The status page says what each queued run is waiting for.

**Scripts before and after.** A task may name `before` scripts, run outside Revit before the files are looked for
(if one fails, no file is opened), and `after` scripts, run once the files are done. `after` is skipped if no file
succeeded or the run was stopped early, unless `"after_always": true`. An `after` script gets each file, its state
and message from `rbp.results()`. Cancelling a run runs neither.

**Cloud models.** A file list may name a cloud model as RBP does, `<Revit version> <project id> <model id> [region]`
with region `US`, `EU` or `AUS`. The server passes the line to RBP as it is, and rejects an unknown region or a
missing version. RBP opens a cloud model **live**: detach does not apply. It needs a licensed, signed in Revit.

## Chains

A chain is a file in the library's `_chains` folder: `{ "tasks": ["family-report",
"save-missing-families"] }`. A project offers it by listing it under `"chains"`, and needs the
file sets and values of every step.

A task may be in a chain or flow more than once. Each step takes what the nearest step before it
gathered. Each step is queued as its own run, and no other run of the project comes between them. A step which does not
succeed stops the chain: the later ones are `skipped`. A step whose file list script chooses no
files is `nothing_to_do`, and the chain carries on. Steps can be switched off when starting.

`rbp.output_of("family-report")` is the output folder of that task's step in the chain, or, if
it was switched off or the run is not a chain, of its last successful run on the project.
Repeating a step ("Run again") runs that step alone.

## Flow builder

`/flows` on the web page puts tasks together as blocks, run from the top. Add them, order them,
change a step's settings (instances, seconds between them, time limit, worksets), then **Check**
against a project, **Save** and **Run**. Check reports missing file sets and values, scripts
not found and steps in the wrong order, without opening Revit. A flow runs as a chain does, on
any project, whatever tasks the project lists.

Flows are saved in the `flows` folder beside the projects folder (`flows` in the settings), not
in the library. The library's chains are shown too; change one and save it under another name.

A task can tell the builder about itself: `title`, `description`, `needs_output_of` (the tasks
whose output its scripts read with `rbp.output_of`) and `changes_models`, set if it saves,
synchronises or moves files. Running anything checks it first, then says for each step how many
files it works on and whether models change.

**Gathering files.** A task with `"provides_files": "families"` has one script which lists files
with `rbp.set_files`, outside Revit. In a flow or chain, later steps with
`"uses_files": "families"` take that list instead of the project's file set. It declares the
values a step can set, e.g. a folder:

```json
{
  "provides_files": "families",
  "scripts": ["gather_files/gather_files.py"],
  "settings": [{ "name": "gather_folder", "label": "Folder", "default": "the project's root" }]
}
```

**Help** for those using the pages is at `/help`.

**The status page** shows what is running and queued first, then finished runs with how many
files did not succeed and how long they took; projects are started from the list beside them.
If the server stops answering, the page says since when what it shows is out of date.

**The console** shows a log in sections which open and close: start up, one per file (with the
scripts and dialog boxes inside), and shut down. Errors are marked, their sections open, and
**Next error** steps through them. A log cut off by a crash, or still being written, is shown
as far as it goes. The rules are in `src-js/status/logview/parser.ts`.

## Blocks of your own

`/blocks` makes a block from a script sent to a project, usually one which has worked in a live
session (its row there has **Make a block from it**). Give it a title, the file set it works on
or gathers, the values it reads and how to run it. It then appears in the flow builder and the
project settings like any task of the library.

The block keeps its own copy of the project's sent scripts, so helpers can be imported and later
trials do not change it. To update it, send the script again and save the block with **Copy the
scripts again**. Blocks are kept in the `blocks` folder beside the projects folder (`blocks` in
the settings), not in the library; to keep one for good, move its task and scripts into the
library and commit them. A block used by a flow, a project or a waiting run cannot be deleted.

A session rolls a script's changes back, so working there does not show that a script saves or
synchronises as it should.

## Several Revit instances

A task with `"instances": 4` has that many Revit instances take files from one queue, up to the
server's `max_instances` (see [The queue](#the-queue)) and started some seconds apart: `instance_stagger_s` in
the task, otherwise in the server settings, otherwise 60. The scripts
must be able to write their output side by side.

## Live session

For trying and debugging scripts: Revit opens one file of a project, detached and with all
worksets, and waits. Scripts are sent to it and run one after another, without opening the model again.

```
python3 vm.py user@host session start house 01_Revit\\Model.rvt
python3 vm.py user@host session run check_walls.py        # sends the file and runs it
python3 vm.py user@host session end
```

The web page does the same: **Live session…** on a project, choose the file, then pick or send a
script and press **Run**. Sending alone runs nothing.

- What a script changes in the model is **rolled back** after it, unless it is run with
  "keep its changes" (`--keep`). Saving, synchronising and files it writes are not undone.
- The script and the modules in the script folders and shared libraries are read again for
  every run, so edits apply at once. `rbp` works; each run gets its own output folder.
- A session takes one Revit place until it is ended or has been idle for 30 minutes. Other runs
  of its project wait; see [The queue](#the-queue).
- A script which takes more than 10 minutes ends the session, as Revit has to be closed to
  stop it.

**Sent scripts** are kept in the data folder for their project, outside the library and git, and
can be in folders: `send <project> helpers.py --as checks/helpers.py`. Sending a script means
running code on the Revit machine, so these endpoints need the token even to read.

## Settings file

`rbp-server --config server.json`; see [the example](remote/server.example.json). Relative
paths start in the file's folder. `library` and `projects` turn projects on; `libraries` names
shared library folders for each Revit version.

With `open_view`, any machine on the local network can read status, projects and console output
without the token. Starting and cancelling still need it. Addresses outside the local network
are refused, as are requests made to a host name other than the machine's own (add others to
`hosts`). There is no TLS.

## Starting and stopping from another computer

For a Revit machine reached over SSH (Windows' OpenSSH Server, with a key). On the Revit
machine, once, from `server\remote`:

```
powershell -ExecutionPolicy Bypass -File setup-task.ps1 -Settings C:\rbp\server.json -Lan
```

It registers the scheduled task `rbp-task-server`, which starts the server in the logged-on
desktop (`-AtLogon` also starts it at logon). `-Lan` opens the port to the local subnet on
private and domain networks, and needs administrator rights. Then, on the other computer:

```
python3 vm.py user@host up                      # pull, build, (re)start, open a tunnel
python3 vm.py user@host projects
python3 vm.py user@host run <project> <task>
python3 vm.py user@host chain <project> <chain> [--skip <task>]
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

**For agents.** [`skill/rbp-task-server`](skill/rbp-task-server/SKILL.md) tells Claude Code, or
another agent with a shell, how to use this API. Copy the folder into `~/.claude/skills` (or a
project's `.claude/skills`) and set `RBP_URL` and `RBP_TOKEN`. The token lets its holder send
and run code on the Revit machine.

| Request | Result |
|---|---|
| `POST /api/tasks` | Queue a task (the format below, with absolute paths) |
| `GET /api/status?state=&since=&until=` | Running, queued and the 20 newest finished runs. With `state` (how a run ended, e.g. `failed`), `since` or `until` (milliseconds since 1970, `until` excluded): up to 100 which match, and `not_shown` for the older ones |
| `GET /api/runs/{id}` | One run |
| `GET /api/about` | The version of Revit Batch Processor in use |
| `GET /api/host` | How many Revit processes are running (Windows) |
| `POST /api/runs/{id}/cancel` | Cancel it |
| `GET /api/runs/{id}/files/{n}/console?from=` | Console output of file `n`, counting from 0 |
| `GET /api/runs/{id}/after/console?from=` | Output of the `after` scripts |
| `GET /api/runs/{id}/list/console?from=` | Output of a file list script |
| `GET /api/projects` | Projects and their tasks, with what is wrong with any of them |
| `POST /api/projects/{project}/tasks/{task}/run` | Queue a project's task |
| `POST /api/projects/{project}/chains/{chain}/run` | Queue a chain; `{"skip": [3, "task"]}` leaves out step 3, counting from 1, and every step of `task` |
| `PUT`, `GET`, `DELETE /api/projects/{project}/scripts/{path}.py` | Send, read or remove a script |
| `GET /api/projects/{project}/scripts` | List the scripts sent for a project |
| `POST /api/projects/{project}/session` | Start a live session: `{"file": "relative.rvt"}`, optionally `open`, `idle_minutes`, `request_seconds` |
| `GET /api/projects/{project}/files` | Files of its file sets, and those earlier runs worked on |
| `GET /api/session` | The session which is queued or running |
| `POST /api/session/run` | `{"script": "name.py", "keep_changes": false}` |
| `POST /api/session/end` | End it |
| `GET /api/blocks` | The task templates; `made` marks those made on the page |
| `GET /api/blocks/{name}/definition` | A made block: its task, source scripts, `revision` and what uses it |
| `PUT`, `DELETE /api/blocks/{name}` | Save or delete it: `{"task": {…}, "source": {"project": "…", "script": "…"}, "revision": "…"}` |
| `GET /api/flows` | Saved flows and the library's chains |
| `PUT`, `DELETE /api/flows/{name}` | Save or delete a flow: `{"steps": [{"task": "name"}]}` |
| `POST /api/flow-check` | `{"project": "name", "steps": [...]}`: what would stop it |
| `POST /api/projects/{project}/flows/{name}/run` | Run one; `skip` as for a chain |
| `GET /api/projects/{project}/settings` | A project's file, its `revision`, and the `problems` of its tasks |
| `PUT /api/projects/{project}/settings` | Save it: `{"project": {…}, "revision": "…"}`, without `revision` for a new one |
| `GET /api/library/scripts` | The library's scripts |
| `POST /api/runs/{id}/again` | Repeat a run; `{"failed_only": true}` for its unsuccessful files |

## Reaching it from other machines

As started, the server can be reached from its own machine only. To let others on the same network use it:

1. Start it with `--listen 0.0.0.0:8740`.
2. Have an administrator allow the port through Windows Firewall. Neither the server nor an installer does this
   for you; only `remote\setup-task.ps1` does, and only if given `-Lan`. In PowerShell run as administrator:

   ```powershell
   New-NetFirewallRule -DisplayName "RBP task server" -Direction Inbound -Protocol TCP -LocalPort 8740 `
     -Action Allow -Profile Domain,Private -RemoteAddress LocalSubnet
   ```

3. Open `http://<machine name>:8740` from another machine.

`LocalSubnet` limits it to the machine's own subnet; widen `-RemoteAddress` if your users are on others. If Windows
asked about `rbp-server.exe` earlier and the question was dismissed, it may have left a rule which blocks it, and a
blocking rule wins: remove it under *Inbound Rules*.

With `"open_view": true` in the settings file, as the installer writes it, anyone who can reach the port can watch
runs and read logs without signing in; running and changing things needs
the token. The traffic is plain HTTP, so the token can be read on the way: use it on a network you trust, and never
forward the port to the internet.

To remove the rule: `Remove-NetFirewallRule -DisplayName "RBP task server"`.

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

Dynamo scripts, notifications and scheduled runs.

## Front end

React and TypeScript in `src-js/`. The build in `web/` is committed and compiled into the
server, so building the server needs no Node. After a change (Node 24 or later):

```
npm ci
npm run typecheck && npm test && npm run build
```

`npm run dev` serves the pages as they are edited, using the API of a server on port 8741.
Rules for the code: [`docs/task_server_coding_conventions.md`](../docs/task_server_coding_conventions.md).

## Test

```
cargo test
```

## Code signing policy

**Releases are not signed yet.** The plan is to sign them through the SignPath Foundation's programme for open
source projects. Once the project has been accepted, this section will carry their credit:
"Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org)".

**What is signed:** only `rbp-server.exe` and the installer built from this repository, by the
[installer workflow](../.github/workflows/task_server_installer.yml). Revit Batch Processor and Revit are not
part of the installer and are not signed by this project.

**Team roles**

- Committers and reviewers: [@jchristel](https://github.com/jchristel)
- Approvers, who approve each release for signing: [@jchristel](https://github.com/jchristel)

Changes from anyone else are reviewed before they are merged.

**Privacy:** This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it. The server answers the browsers and tools which
connect to it, and listens on its own machine only unless set otherwise. Scripts run by a task, and Revit and
Revit Batch Processor themselves, are not covered: what they send is up to them.
