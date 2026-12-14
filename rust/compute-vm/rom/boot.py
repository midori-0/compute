# Runs when a computer starts: runs /startup.py if the computer has one, otherwise the
# built-in terminal program from the ROM.
import computer
import fs
import host
import traceback

if fs.exists("/startup.py"):
    path = "/startup.py"
    # A Handheld Programmer shows what the computer runs.
    host.call("program", path)
else:
    path = "/rom/programs/terminal.py"
try:
    # Read without open() and passed straight on, so no file object gets built and
    # nothing here holds the source while the program runs.
    computer.run(host.call("fs.read", path, False), path)
except BaseException:
    # Shown the way the terminal shows a program's error. The computer then turns off.
    traceback.print_exc()
