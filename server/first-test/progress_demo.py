# First test script for the task server. It only reads the model.
#
# Progress is reported by printing a line which ends in "label: 3 of 12".
# No calls to the server are needed: it reads the console output.

import clr
import System

clr.AddReference("RevitAPI")
from Autodesk.Revit.DB import FilteredElementCollector, Level

import revit_script_util
from revit_script_util import Output

doc = revit_script_util.GetScriptDocument()

Output("Hello Revit world!")
Output("Model: " + doc.Title)
Output("Levels: " + str(FilteredElementCollector(doc).OfClass(Level).GetElementCount()))

STEPS = 20
for step in range(1, STEPS + 1):
    System.Threading.Thread.Sleep(1000)  # pretend to work, so there is time to watch
    Output("Demo progress: " + str(step) + " of " + str(STEPS))

Output("Done.")
