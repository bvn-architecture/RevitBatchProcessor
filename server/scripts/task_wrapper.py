# Revit Batch Processor task server: wrapper task script.
#
# Runs inside Revit. BatchRvt treats it as the task script; it runs the task's own
# scripts in order and records what happened for the server.
#
# The job file path arrives as the RBP task data.

import clr
import System
from System.IO import File, Path

import exception_util
import json_util
import path_util
import revit_script_util
import script_util
from revit_script_util import Output

from Newtonsoft.Json.Linq import JObject, JValue


def ReadJob():
    return json_util.DeserializeToJObject(File.ReadAllText(revit_script_util.GetTaskData()))


def WriteEvent(eventsPath, **values):
    record = JObject()
    for name, value in values.items():
        record[name] = JValue(value)
    File.AppendAllText(eventsPath, json_util.ToString(record) + "\n")
    return


def Main():
    job = ReadJob()
    eventsPath = str(job["events_path"])
    WriteEvent(eventsPath, event="started")
    if job["context_path"] and str(job["context_path"]):
        # read by rbp.py
        System.Environment.SetEnvironmentVariable("RBP_CONTEXT", str(job["context_path"]))
    for folder in job["python_path"]:
        path_util.AddSearchPath(str(folder))
    scripts = [str(script) for script in job["scripts"]]
    for number, scriptFilePath in enumerate(scripts, 1):
        WriteEvent(
            eventsPath,
            event="script",
            name=Path.GetFileName(scriptFilePath),
            number=number,
            count=len(scripts),
        )
        Output()
        Output("Running script: " + scriptFilePath)
        try:
            script_util.ExecuteScript(scriptFilePath)
        except SystemExit as e:
            if e.code not in (None, 0):
                message = scriptFilePath + " exited with " + str(e.code)
                WriteEvent(eventsPath, event="finished", status="error", message=message)
                return
        except BaseException as e:
            message = scriptFilePath + "\n" + exception_util.GetExceptionDetails(e)
            WriteEvent(eventsPath, event="finished", status="error", message=message)
            raise  # so that RBP also logs it
    WriteEvent(eventsPath, event="finished", status="ok")
    return


Main()
