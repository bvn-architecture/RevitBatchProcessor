#
# Revit Batch Processor
#
# Copyright (c) 2020  Dan Rumery, BVN
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <http://www.gnu.org/licenses/>.
#
#

import clr
import System

try:
    clr.AddReference("System.Diagnostics.Process")
except: pass

import batch_rvt_util
from batch_rvt_util import RevitVersion

def StartRevitProcess(revitVersion, initEnvironmentVariables):
    revitExecutableFilePath = RevitVersion.GetRevitExecutableFilePath(revitVersion)
    psi = System.Diagnostics.ProcessStartInfo(revitExecutableFilePath)
    psi.UseShellExecute = False
    psi.RedirectStandardError = True
    psi.RedirectStandardOutput = True
    psi.WorkingDirectory = RevitVersion.GetRevitExecutableFolderPath(revitVersion)
    initEnvironmentVariables(psi.EnvironmentVariables)
    psi.EnvironmentVariables["RVT_ORIGIN"] = "RBP"
    # Opt-in extra command line for Revit, e.g. "/viewer" on a machine without a licence.
    revitArguments = System.Environment.GetEnvironmentVariable("BATCHRVT__REVIT_ARGUMENTS")
    if not str.IsNullOrWhiteSpace(revitArguments):
        psi.Arguments = revitArguments
    revitProcess = System.Diagnostics.Process.Start(psi)
    return revitProcess

