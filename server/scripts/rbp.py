"""What the task server tells a script about its run.

    import rbp

    folder = os.path.join(rbp.output_folder, "IFC")
    prefix = rbp.value("view_prefix")
    reports = rbp.output_of("family-report")
    rbp.set_files(paths)          # in a file list script

Works inside Revit and in the scripts run outside it. It avoids `json` and `codecs`,
which are not reliably available to scripts inside Revit.
"""

import os

try:
    from System import Environment
    from System.IO import File
except ImportError:  # CPython
    Environment = File = None


def _read_context():
    name = "RBP_CONTEXT"
    path = os.environ.get(name) or (Environment and Environment.GetEnvironmentVariable(name))
    if not path:
        raise RuntimeError("rbp works only in a run started by the task server")
    if File:
        text = File.ReadAllText(path)
    else:
        with open(path, "rb") as source:
            text = source.read().decode("utf-8")
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


_context = _read_context()

project = _context["project"]
task = _context["task"]
project_root = _context["root"]
#: a new folder for this run
output_folder = _context["output_folder"]


def value(name, default=None):
    """A value of the project."""
    return _context.get("value." + name, default)


def output_of(task):
    """The output folder of another task on this project: of the earlier step in a chain,
    otherwise of the task's last successful run."""
    folder = _context.get("output_of." + task)
    if folder is None:
        raise RuntimeError("there is no output of the task '{}' to use".format(task))
    return folder


def _read_text(path):
    if File:
        return File.ReadAllText(path)
    with open(path, "rb") as source:
        return source.read().decode("utf-8")


def results():
    """In an `after` script: a list of (file, state, message), one for each file of the run.
    The state is "succeeded", or what went wrong. Empty if no file was reached."""
    path = _context["results"]
    if not os.path.exists(path):
        return []
    lines = _read_text(path).splitlines()
    return [(file, state, message) for state, message, file in (line.split("\t", 2) for line in lines)]


def set_files(paths):
    """The files to process. Relative paths start at the project's root."""
    text = "".join(path + "\n" for path in paths)
    if File:
        File.WriteAllText(_context["files_out"], text)
    else:
        with open(_context["files_out"], "wb") as target:
            target.write(text.encode("utf-8"))
