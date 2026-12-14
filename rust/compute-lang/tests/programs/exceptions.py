# Exceptions, finally, and error messages.
def divide(a, b):
    try:
        result = a / b
    except ZeroDivisionError as e:
        print("error:", e)
        return None
    else:
        print("ok")
        return result
    finally:
        print("finally")

print(divide(1, 2))
print(divide(1, 0))

class AppError(Exception):
    pass

class NotFound(AppError):
    def __init__(self, what):
        super().__init__(f"{what} not found")
        self.what = what

try:
    raise NotFound("file")
except AppError as e:
    print(type(e).__name__, e, e.what, e.args, isinstance(e, Exception))

def finally_return():
    try:
        return "try"
    finally:
        print("cleanup runs")

print(finally_return())

for i in range(3):
    try:
        if i == 1:
            continue
        print("loop", i)
    finally:
        print("finally", i)

try:
    try:
        raise ValueError("inner")
    except ValueError as e:
        raise RuntimeError("outer") from e
except RuntimeError as e:
    print(e, "caused by", repr(e.__cause__))

try:
    try:
        1 / 0
    except ZeroDivisionError:
        raise KeyError("during handling")
except KeyError as e:
    print(repr(e), type(e.__context__).__name__)

def reraiser():
    try:
        [][1]
    except IndexError:
        print("logging and re-raising")
        raise

try:
    reraiser()
except IndexError as e:
    print("re-raised:", e)

errors = []
for case in [lambda: {}["missing"], lambda: [1][5], lambda: int("x"), lambda: None.attr, lambda: 1 + "a", lambda: undefined_name, lambda: (1, 2)[0:1][5]]:
    try:
        case()
    except (KeyError, IndexError) as e:
        errors.append(("lookup", type(e).__name__))
    except Exception as e:
        errors.append(("other", type(e).__name__))
print(errors)

try:
    raise ValueError
except ValueError as e:
    print("bare class raised:", repr(e), e.args)

try:
    assert 1 == 2, "math is broken"
except AssertionError as e:
    print("assert:", e)

def gen():
    yield 1
    raise ValueError("from generator")

try:
    for x in gen():
        print("gen value", x)
except ValueError as e:
    print("caught", e)

try:
    next(iter([]))
except StopIteration:
    print("StopIteration caught")

result = []
try:
    for i in range(5):
        try:
            if i == 3:
                break
            result.append(i)
        finally:
            result.append("f")
finally:
    result.append("outer")
print(result)

def nested_finally():
    out = []
    try:
        try:
            raise TypeError("t")
        finally:
            out.append("inner finally")
    except TypeError:
        out.append("handled")
    finally:
        out.append("outer finally")
    return out

print(nested_finally())
print(repr(ValueError("x")), repr(KeyError("k")), str(KeyError("k")), repr(Exception()), str(Exception(1, 2)))

# "raise ... from" hides the context in tracebacks, but keeps it.
try:
    try:
        1 / 0
    except ZeroDivisionError:
        raise KeyError("hidden") from None
except KeyError as e:
    print(e.__cause__, e.__suppress_context__, type(e.__context__).__name__)


class Custom(Exception):
    pass


print(ValueError().__suppress_context__, Custom().__suppress_context__)
