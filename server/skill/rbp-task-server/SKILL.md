---
name: rbp-task-server
description: Use to work with a Revit Batch Processor task server - see what it is running, read logs, run tasks, chains and flows on a project, try a Revit script in a live session, or make a block from a script which worked.
---

# Revit Batch Processor task server

An HTTP API on the Windows machine which runs Revit. The full list of requests is under
"API" in `server/README.md` of the RevitBatchProcessor repository.

## Connecting

Take the address from `RBP_URL` (e.g. `http://machine:8741`) and the token from `RBP_TOKEN`.
If they are not set, ask for them. Never print the token or write it into a file.

```
curl -sS -H "Authorization: Bearer $RBP_TOKEN" "$RBP_URL/api/status"
```

Bodies are JSON with `Content-Type: application/json`, except a script, which is sent as text.

## Rules

- Running anything opens Revit on a shared machine. Look at `/api/status` first and say what
  is already running or queued.
- Ask before you: start a run or a session, send a script, cancel a run you did not start,
  or save or delete settings, flows or blocks. Name the project and what will run.
- Cancel, end and delete only what you started, unless the user names something else.
- A script which changes models can save or synchronise them. Say so before running one, and
  do not repeat a failed run of one without asking: a change can be applied twice.

## Look

| Request | Gives |
|---|---|
| `GET /api/status` | `running`, `queued`, `recent`, Revit places in use; `?state=failed&since=<ms>` to filter |
| `GET /api/runs/{id}` | One run and each file's state and message |
| `GET /api/runs/{id}/files/{n}/console` | A file's log, `n` from 0; `list/console` and `after/console` for the other scripts |
| `GET /api/projects` | Projects, their tasks, and what is wrong with any |
| `GET /api/projects/{project}/files` | Files a live session can open |
| `GET /api/blocks`, `GET /api/flows` | What can be put in a flow (`changes_models` marks tasks which save or move files), and the saved flows and chains |

A run is over when its `state` is neither `queued` nor `running`. Only `succeeded` means every
file worked. Runs take minutes to hours: check every 30 seconds or less often.

## Run

- `POST /api/projects/{project}/tasks/{task}/run`
- `POST /api/projects/{project}/chains/{chain}/run`, or `.../flows/{name}/run`, with `{}` or
  `{"skip": [3, "task"]}`
- `POST /api/flow-check` with `{"project": "name", "steps": [{"task": "name"}]}` first: it
  reports what would stop a flow, without opening Revit
- `POST /api/runs/{id}/again` with `{"failed_only": true}`
- `POST /api/runs/{id}/cancel`

Each run answers with its `id` (`ids` too for chains and flows).

## Try a script

A live session keeps one file open in Revit. Scripts run in it one after another and their
changes are rolled back, unless `keep_changes` is true. Saving, synchronising and files a script
writes are **not** undone.

1. `PUT /api/projects/{project}/scripts/{name}.py`, the script as the body. Send helper modules
   the same way.
2. `POST /api/projects/{project}/session` with `{"file": "path relative to the project root"}`
3. `GET /api/session` until `session.ready`
4. `POST /api/session/run` with `{"script": "name.py"}`, then `GET /api/session` until that
   entry of `session.requests` is `succeeded` or `failed`. Its output is
   `/api/runs/{id}/files/0/console?from=<its console_from>`
5. `POST /api/session/end`. An open session holds up other runs of the project.

Scripts inside Revit are IronPython 2.7 or 3.4, depending on the RBP add-in: write them to run on both. `import rbp` gives `rbp.value("name", default)`,
`rbp.output_folder`, `rbp.project_root` and `rbp.output_of("task")`. Use these, not fixed
paths. Print `label: 3 of 12` to show progress.

## Make a block

Once a script works, it can become a block for flows. A session rolls changes back, so this
does not show that saving works.

`PUT /api/blocks/{name}`:

```json
{
  "task": {"title": "Check walls", "uses_files": "models", "scripts": []},
  "source": {"project": "house", "script": "check_walls.py"}
}
```

The server copies the project's sent scripts and fills in `scripts`. To change a block, read
`GET /api/blocks/{name}/definition` and send its `task` back with its `revision`; add `source`
only to copy the scripts again.
