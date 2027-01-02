# Revit Batch Processor task server: wrapper task script.
#
# Runs inside Revit. BatchRvt treats it as the task script; it runs the task's own
# scripts in order and records what happened for the server.
#
# The job file path arrives as the RBP task data.

import sys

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


class ConsoleWriter(object):
    """Stands in for sys.stdout: inside Revit what a script prints is otherwise lost."""

    def __init__(self):
        self.pending = ""

    def write(self, text):
        lines = (self.pending + text).split("\n")
        self.pending = lines.pop()
        for line in lines:
            Output(line.rstrip("\r"))

    def flush(self):
        if self.pending:
            Output(self.pending)
            self.pending = ""


def Prepare(job):
    # Test these for None only: the truth of a JSON value is a conversion to Boolean,
    # which fails for a string.
    contextPath = job["context_path"]
    if contextPath is not None and str(contextPath) != "":
        # read by rbp.py
        System.Environment.SetEnvironmentVariable("RBP_CONTEXT", str(contextPath))
    for folder in job["python_path"]:
        path_util.AddSearchPath(str(folder))
    return [str(script) for script in job["scripts"]]


def Main():
    original = sys.stdout, sys.stderr
    sys.stdout = sys.stderr = ConsoleWriter()
    try:
        RunScripts()
    finally:
        sys.stdout.flush()
        sys.stdout, sys.stderr = original


def RunScripts():
    job = ReadJob()
    eventsPath = str(job["events_path"])
    # lets the server watch this Revit, among others which may be running
    WriteEvent(eventsPath, event="started", pid=System.Diagnostics.Process.GetCurrentProcess().Id)
    try:
        scripts = Prepare(job)
    except BaseException as e:
        # reported as an error, not left to look like a crash of Revit
        message = "cannot prepare the scripts\n" + exception_util.GetExceptionDetails(e)
        WriteEvent(eventsPath, event="finished", status="error", message=message)
        raise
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
