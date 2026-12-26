# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
import clr

clr.AddReference("RevitAPI")
from Autodesk.Revit.DB import FilteredWorksetCollector, WorksetKind

import revit_script_util
from revit_script_util import Output

doc = revit_script_util.GetScriptDocument()

if doc.IsWorkshared:
    worksets = list(FilteredWorksetCollector(doc).OfKind(WorksetKind.UserWorkset))
    isOpen = len([w for w in worksets if w.IsOpen])
    Output("STEP1-WORKSETS open=" + str(isOpen) + " total=" + str(len(worksets)))
else:
    Output("STEP1-WORKSETS not workshared")
Output("Path: " + doc.PathName)
