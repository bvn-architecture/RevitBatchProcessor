"""Keeps the open model and runs scripts sent to the server, one after another.

The server runs this as the only script of a live session. It writes a request as a file
NNNN.json in the session's requests folder; a file named `end` finishes the session, as does
being idle for too long. Progress is reported in the run's events file.
"""

import os
import sys
import time

import clr
import System
from System.IO import File, Path

clr.AddReference("RevitAPI")
clr.AddReference("Newtonsoft.Json")
from Autodesk.Revit.DB import TransactionGroup
from Newtonsoft.Json.Linq import JObject, JValue

import exception_util
import json_util
import revit_script_util
import script_util
from revit_script_util import Output

POLL_SECONDS = 0.5
# how often a file another process holds is tried before it is an error
READ_TRIES = 20


def Read(path):
    # a file that has just appeared can still be held by something else, a virus
    # scanner for one: Windows then refuses the read for a moment
    for attempt in range(1, READ_TRIES + 1):
        try:
            text = File.ReadAllText(path)
        except IOError:
            if attempt == READ_TRIES:
                raise
            time.sleep(POLL_SECONDS)
        else:
            return json_util.DeserializeToJObject(text)


def WriteEvent(eventsPath, **values):
    record = JObject()
    for name, value in values.items():
        record[name] = JValue(value)
    File.AppendAllText(eventsPath, json_util.ToString(record) + "\n")


def Unload(folders):
    """Forgets the modules of these folders, so that edited ones are read again."""
    prefixes = [os.path.normcase(os.path.abspath(folder)) + os.sep for folder in folders]
    for name, module in list(sys.modules.items()):
        path = getattr(module, "__file__", None)
        if not path or name == "__main__":
            continue
        path = os.path.normcase(os.path.abspath(path))
        if any(path.startswith(prefix) for prefix in prefixes):
            del sys.modules[name]


def RunScript(path):
    """Returns why it failed, or None."""
    try:
        script_util.ExecuteScript(path)
    except SystemExit as e:
        if e.code not in (None, 0):
            return "exited with " + str(e.code)
    except BaseException as e:
        details = exception_util.GetExceptionDetails(e)
        Output(details)
        return details
    return None


def Run(request):
    contextPath = str(request["context"])
    os.environ["RBP_CONTEXT"] = contextPath  # read by rbp.py
    System.Environment.SetEnvironmentVariable("RBP_CONTEXT", contextPath)
    Unload([str(folder) for folder in request["folders"]])

    script = str(request["script"])
    keep = str(request["keep_changes"]).lower() == "true"
    searchPath = list(sys.path)
    group = TransactionGroup(revit_script_util.GetScriptDocument(), "rbp live session")
    group.Start()
    failure = None
    try:
        failure = RunScript(script)
    finally:
        sys.path[:] = searchPath
        try:
            if keep:
                group.Assimilate()
            else:
                group.RollBack()
        except BaseException as e:
            # e.g. the script left a transaction open
            failure = "the changes could not be " + ("kept: " if keep else "rolled back: ")
            failure += exception_util.GetExceptionDetails(e)
            Output(failure)
    return failure


def Main():
    job = Read(revit_script_util.GetTaskData())
    eventsPath = str(job["events_path"])
    session = job["session"]
    requests = str(session["requests"])
    idleSeconds = float(str(session["idle_s"]))

    Output("The session is ready.")
    WriteEvent(eventsPath, event="ready")
    number = 1
    idleSince = time.time()
    while True:
        requestPath = Path.Combine(requests, "%04d.json" % number)
        if File.Exists(requestPath):
            request = Read(requestPath)
            Output()
            Output("== request %d: %s" % (number, str(request["script"])))
            WriteEvent(eventsPath, event="request", number=number)
            failure = Run(request)
            Output("== request %d %s" % (number, "failed" if failure else "succeeded"))
            sys.stdout.flush()
            WriteEvent(
                eventsPath,
                event="request_done",
                number=number,
                ok=failure is None,
                message=failure or "",
            )
            number += 1
            idleSince = time.time()
        elif File.Exists(Path.Combine(requests, "end")):
            Output("The session was ended.")
            break
        elif time.time() - idleSince >= idleSeconds:
            Output("The session ended after being idle.")
            break
        else:
            time.sleep(POLL_SECONDS)


Main()
