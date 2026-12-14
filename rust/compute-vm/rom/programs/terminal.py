# The built-in terminal: what a computer runs when it has no /startup.py.
#
# Shows "ComputeOS <version>", then a "> " prompt. Typing the name of any program on the
# computer (a .py file anywhere on its disk or the discs in /discs, typed without ".py")
# runs it; the rest of the line is passed to the program as argv. While typing, the rest
# of the best-matching name appears in grey, and Tab completes it. Programs whose names
# clash are typed as paths, such as "games/snake". A program saved while the prompt
# waits, such as from a Handheld Programmer, can be typed at once.
#
# The built-in programs in /rom/programs, such as edit and clear, run the same way. A
# program on the disk with the same name runs instead, and the built-in one is then typed
# as "rom/edit".
#
# A Handheld Programmer with a Link Card can run a file too: its Run answers the prompt in
# place of a typed line, and the terminal shows the program's name as if it had been
# typed. The terminal tells the VM what is running, so the Programmer can show it.
#
# A program that stops with an error shows Python's traceback, each step with its line of
# source. The terminal's own steps are left out.
import computer
import events
import fs
import host
import screen
import traceback


def find_programs():
    """Maps each name a program can be run by to its path."""
    by_name = {}
    stack = ["/"]
    while stack:
        folder = stack.pop()
        try:
            entries = fs.listdir(folder)
        except OSError:
            # Gone meanwhile, such as a disc taken out of its drive.
            continue
        subdirs = []
        for entry in entries:
            path = folder + entry if folder == "/" else folder + "/" + entry
            if path == "/rom":
                continue
            try:
                is_dir = fs.isdir(path)
            except OSError:
                continue
            if is_dir:
                subdirs.append(path)
            elif entry.endswith(".py"):
                name = entry[:-3]
                if name in by_name:
                    by_name[name].append(path)
                else:
                    by_name[name] = [path]
        for path in reversed(subdirs):
            stack.append(path)
    programs = {}
    for name, paths in by_name.items():
        if len(paths) == 1:
            programs[name] = paths[0]
        else:
            # Clashing names are run by their path, without the leading "/" and ".py".
            for path in paths:
                programs[path[1:-3]] = path
    for entry in fs.listdir("/rom/programs"):
        name = entry[:-3]
        if entry.endswith(".py") and name != "terminal":
            programs["rom/" + name if name in by_name else name] = "/rom/programs/" + entry
    return programs


def run(path, argv):
    host.call("program", path)
    try:
        # Read without open() and passed straight on, so nothing here holds the source
        # while the program runs.
        computer.run(host.call("fs.read", path, False), path, argv)
    except KeyboardInterrupt:
        print()
    except Exception:
        traceback.print_exc()
    finally:
        # Drop any @events.on handlers left behind by the program and restore white text.
        events.clear()
        screen.set_text_color(0xFFFFFF)


def name_of(path, programs):
    """The name a program is typed by, or its path if it has none."""
    for name in programs:
        if programs[name] == path:
            return name
    return path


screen.set_text_color(0xFFFFFF)
if "--stopped" in argv:
    print("Stopped from a Handheld Programmer.")
else:
    print("ComputeOS " + computer.version())
while True:
    # Taken before the programs are found, so a file saved while they are is noticed too.
    files = host.call("fs.stamp")
    programs = find_programs()
    host.call("program", None)
    try:
        line = host.call("input", "> ", sorted(programs.keys()), files)
    except KeyboardInterrupt:
        continue
    if line is None:
        # The computer's files changed while the prompt waited, perhaps saved from a
        # Handheld Programmer: the programs are found again and the line carries on.
        continue
    if type(line) is list:
        # A Handheld Programmer's Run, which may name a file it has just saved.
        path = line[1]
        if host.call("fs.stamp") != files:
            programs = find_programs()
        name = name_of(path, programs)
        print(name)
        run(path, [name])
        continue
    words = line.split()
    if not words:
        continue
    name = words[0]
    if name in programs:
        run(programs[name], words)
    else:
        print("No program named '" + name + "'")
