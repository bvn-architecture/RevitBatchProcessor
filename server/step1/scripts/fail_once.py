# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
# Fails on one attempt and succeeds on the next, so it can be run again and again.
from System.IO import File, Path

from revit_script_util import Output

marker = Path.Combine(Path.GetTempPath(), "rbp-step1-fail-once.txt")
if not File.Exists(marker):
    File.WriteAllText(marker, "failed once")
    raise Exception("STEP1 deliberate first-attempt failure")
File.Delete(marker)
Output("STEP1-RETRY succeeded")
