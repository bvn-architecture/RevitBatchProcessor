RBP Task Server
===============

Needs Revit Batch Processor, and Revit, on this machine.

Start it from the Start menu: "RBP Task Server". A window opens with the server, and the
browser with its page. Closing the window stops the server. Stay logged on while it works:
Revit needs a desktop.

Settings, projects, flows, blocks and run history are in

    %LOCALAPPDATA%\RbpTaskServer

The first start writes server.json there. Edit it to change the script library, Python or the
port, then start the server again. Upgrading and uninstalling leave that folder alone.

Other machines cannot reach the server until it is told to listen for them and an
administrator opens the port: see "Reaching it from other machines" in README.md.
