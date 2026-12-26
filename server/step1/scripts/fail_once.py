# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
# Fails on one attempt and succeeds on the next, so it can be run again and again.
from System import Environment
from System.IO import File, Path

from revit_script_util import Output

# Not the temp folder: that can differ from one Revit session to the next.
localData = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)
marker = Path.Combine(localData, "rbp-step1-fail-once.txt")
Output("Marker: " + marker + ", present: " + str(File.Exists(marker)))
if not File.Exists(marker):
    File.WriteAllText(marker, "failed once")
    raise Exception("STEP1 deliberate first-attempt failure")
File.Delete(marker)
Output("STEP1-RETRY succeeded")
