# Live session: outline

Written 27 December 2026. Built, apart from the points noted in [the server README](../server/README.md); see
[the features](task_server_features.md).

## Aim

Try a script against an open model, change it, and try again, without waiting for Revit to open
the model each time. For testing and debugging scripts; script output is all that is needed,
so nobody has to look at the model in Revit.

## How it works

1. **Start a session** on one file of a project. Revit opens it, detached, as for any run.
2. A script of the server's, inside Revit, then **waits for requests** instead of closing.
3. **Run a script** in the session. Its output appears as it is written; errors come with the
   traceback. Edit the script and run it again.
4. **End the session**, or it ends by itself after being idle. The model is never saved by the
   server.

| Point | Suggestion |
|---|---|
| Changes a test makes | Rolled back after each run, so every run starts from the same model. Can be switched off to build on the last run |
| What cannot be rolled back | Saving, synchronising, exporting and other files the script writes |
| Edited scripts and libraries | The script is read afresh each time, and modules from its folder and the shared libraries are reloaded |
| Which scripts | Those sent for the project, and those in the script library. Run in place, not from a copy |
| `rbp` | Works as in a run; each request gets its own output folder |
| A script which never ends | A time limit per request. Revit has to be closed to stop it, which ends the session |
| Revit crashes | The session ends with the reason; starting again is one click |
| The queue | A session uses the server while it is open, so other runs wait. Idle limit: 30 minutes |
| Who | Starting and running need the access token, as they run code |

## Sending scripts

Scripts are sent to the server over the API and belong to a project.

| Request | Does |
|---|---|
| `PUT /api/projects/{project}/scripts/{path}.py` | Add or replace a script; the body is the script |
| `GET /api/projects/{project}/scripts` | List the project's scripts |
| `GET /api/projects/{project}/scripts/{path}.py` | Read one back |
| `DELETE /api/projects/{project}/scripts/{path}.py` | Remove one |
| `POST /api/session/run` | Run one in the open session: `{"script": "checks/walls.py"}` |

- They are kept in the server's data folder, under the project's name: not in the script library
  and not in git.
- The path can include folders, so a script can be sent with the modules it imports.
- Only `.py` files, and only inside the project's folder.
- **All of these need the access token**, reading included: sending a script means running code
  on the Revit machine. There is no encryption, so use it on a trusted network only.

## Where it is used

- **Web page:** start a session, pick a script, Run, read the output, End.
- **`vm.py`:** `session start <project> <file>`, `session run <script>`, which sends the file
  and runs it, and `session end`.

## Not included

- Looking at or clicking in the model while the session waits.
- Stepping through a script with a debugger.
- More than one session at a time.

## To decide

| Question | Suggestion |
|---|---|
| Can a normal task run use a sent script? | Not at first. A script which proves itself moves into the library, where git records it |
