# Step 1 test script. Reads the model only. Runs on IronPython 2.7 and 3.4.
# Runs for ten minutes, for the time limit, cancel and restart tests.
import System

from revit_script_util import Output

for second in range(1, 601):
    System.Threading.Thread.Sleep(1000)
    Output("Waiting: " + str(second) + " of 600")
