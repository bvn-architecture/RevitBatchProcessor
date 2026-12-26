# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
import clr

clr.AddReference("RevitAPI")
from Autodesk.Revit.DB import FilteredElementCollector, Level

import revit_script_util
from revit_script_util import Output

doc = revit_script_util.GetScriptDocument()

Output("STEP1-MARKER")
Output("Model: " + doc.Title)
Output("Workshared: " + str(doc.IsWorkshared) + ", detached: " + str(doc.IsDetached))
Output("Levels: " + str(FilteredElementCollector(doc).OfClass(Level).GetElementCount()))
