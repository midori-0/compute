# Tracebacks, formatted as CPython formats them.
#
#     import traceback
#     try:
#         sort_chests()
#     except Exception:
#         traceback.print_exc()    # prints where the error happened, then carries on
#
# Each step shows its line of source, read from the file when the traceback is formatted.
import _traceback

# The computer's own programs, which run every other program. Like CPython's own startup
# code, they are left out of tracebacks.
_OWN = ("/rom/boot.py", "/rom/stopped.py", "/rom/programs/terminal.py")

# After this many identical steps in a row (deep recursion), the rest are counted instead
# of shown, as CPython does.
_REPEATS_SHOWN = 3

_CAUSE = "\nThe above exception was the direct cause of the following exception:\n\n"
_CONTEXT = "\nDuring handling of the above exception, another exception occurred:\n\n"


def print_exc(limit=None, file=None, chain=True):
    """Prints the exception being handled and where it happened, as Python does when a
    program stops with an error. Call it in an except block."""
    text = format_exc(limit, chain)
    if file is None:
        print(text, end="")
    else:
        file.write(text)


def format_exc(limit=None, chain=True):
    """The text print_exc() prints, as a string."""
    e = _traceback.current()
    if e is None:
        return "NoneType: None\n"
    exceptions = [e]
    links = []
    while chain:
        last = exceptions[-1]
        if last.__cause__ is not None:
            older, link = last.__cause__, _CAUSE
        elif last.__context__ is not None and not last.__suppress_context__:
            older, link = last.__context__, _CONTEXT
        else:
            break
        if _contains(exceptions, older):
            break
        exceptions.append(older)
        links.append(link)
    lines = {}
    out = []
    # Oldest first, as CPython prints a chain.
    for i in range(len(exceptions) - 1, -1, -1):
        out.append(_format_one(exceptions[i], limit, lines))
        if i > 0:
            out.append(links[i - 1])
    return "".join(out)


def _contains(exceptions, e):
    for x in exceptions:
        if x is e:
            return True
    return False


def _format_one(e, limit, lines):
    frames = [f for f in _traceback.frames(e) if f[0] not in _OWN]
    if limit is not None:
        frames = frames[:limit] if limit >= 0 else frames[limit:]
    out = []
    if frames:
        out.append("Traceback (most recent call last):\n")
        _format_frames(frames, lines, out)
    try:
        message = str(e)
    except Exception:
        message = "<exception str() failed>"
    name = type(e).__name__
    out.append((name + ": " + message if message else name) + "\n")
    return "".join(out)


def _format_frames(frames, lines, out):
    last = None
    count = 0
    for frame in frames:
        if frame != last:
            _repeated(count, out)
            last = frame
            count = 0
        count += 1
        if count > _REPEATS_SHOWN:
            continue
        file, line, function = frame
        out.append('  File "' + file + '", line ' + str(line) + ", in " + function + "\n")
        source = _source_line(file, line, lines)
        if source:
            out.append("    " + source + "\n")
    _repeated(count, out)


def _repeated(count, out):
    if count > _REPEATS_SHOWN:
        more = count - _REPEATS_SHOWN
        out.append("  [Previous line repeated " + str(more) + " more time" + ("s" if more > 1 else "") + "]\n")


def _source_line(file, line, lines):
    """Line number line of file, stripped, or "" if it can't be read."""
    if file not in lines:
        try:
            with open(file) as f:
                lines[file] = f.read().split("\n")
        except Exception:
            lines[file] = []
    source = lines[file]
    return source[line - 1].strip() if 0 < line <= len(source) else ""
