# Checks the ROM's traceback module against CPython. host.rs runs this on a computer and
# compares out.txt with traceback.expected, which CPython 3.13 wrote (less its ^ marker
# lines, which ComputePy doesn't draw).
import traceback


class Log:
    def __init__(self):
        self.parts = []

    def write(self, text):
        self.parts.append(text)


log = Log()


def boom(n):
    if n == 0:
        raise ValueError("deep")
    boom(n - 1)


try:
    boom(6)
except ValueError:
    log.write(traceback.format_exc())

try:
    try:
        raise KeyError("k")
    except KeyError:
        raise RuntimeError("while handling")
except RuntimeError:
    traceback.print_exc(file=log)

try:
    try:
        raise ValueError("bad")
    except ValueError as e:
        raise TypeError("caused") from e
except TypeError:
    traceback.print_exc(limit=1, file=log)

try:
    try:
        raise ZeroDivisionError("zero")
    except ZeroDivisionError:
        raise KeyError("hidden") from None
except KeyError:
    traceback.print_exc(file=log)
    log.write(str(traceback.format_exc(chain=False).count("Traceback")) + "\n")

try:
    raise ValueError("last")
except ValueError:
    log.write(traceback.format_exc(limit=-1))
    log.write(traceback.format_exc(limit=0))


class Quiet(Exception):
    pass


try:
    raise Quiet
except Quiet:
    traceback.print_exc(file=log)

log.write(traceback.format_exc())

with open("out.txt", "w") as f:
    f.write("".join(log.parts))
