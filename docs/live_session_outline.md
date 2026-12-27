# Live session: outline

Written 27 December 2026. A proposal: nothing here is built yet. It follows chains and parallel
instances.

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
| Which scripts | Run in place, not from a copy, from the script library and any folders the server settings name |
| `rbp` | Works as in a run; each request gets its own output folder |
| A script which never ends | A time limit per request. Revit has to be closed to stop it, and the session reopens the model |
| Revit crashes | The session ends with the reason; starting again is one click |
| The queue | A session uses the server while it is open, so other runs wait. Idle limit: 30 minutes |
| Who | Starting and running need the access token, as they run code |

## Where it is used

- **Web page:** start a session, pick a script, Run, read the output, End.
- **`vm.py`:** `session start <project> <file>`, `session run <script>`, `session end`.

## Not included

- Looking at or clicking in the model while the session waits.
- Stepping through a script with a debugger.
- More than one session at a time.

## To decide

| Question | Suggestion |
|---|---|
| Where are the scripts edited? | If on the machine running Revit, or pulled there with git, the server only needs their path. If on another computer, `vm.py session run` can send the file over each time |
