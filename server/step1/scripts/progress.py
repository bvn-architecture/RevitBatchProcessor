# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
import System

from revit_script_util import Output

for step in range(1, 11):
    System.Threading.Thread.Sleep(1000)
    Output("Step 1 progress: " + str(step) + " of 10")
