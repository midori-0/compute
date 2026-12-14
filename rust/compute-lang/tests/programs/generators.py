# Generators run on the registers inside their object, so everything a frame can do is
# exercised here from inside a generator: calls of every kind, allocation (enough to make
# the heap grow and collect while one is suspended or running), exceptions, nested and
# delegating generators, unpacking and range loops.


def double(x):
    return 2 * x


def with_default(x, y=10):
    return x + y


def star(*args, **kwargs):
    return len(args) + len(kwargs)


class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y

    def norm1(self):
        return abs(self.x) + abs(self.y)


def calls(n):
    for i in range(n):
        p = Point(i, -i)
        yield double(i) + with_default(i) + star(i, i, k=i) + p.norm1() + len(str(i))


print(list(calls(5)))


def allocating(n):
    # Each item builds lists and strings, so the heap grows and collects while this
    # generator is running and while it is suspended.
    keep = []
    for i in range(n):
        row = [str(j) * 3 for j in range(i % 7 + 1)]
        keep.append(row)
        text = "-".join(row)
        yield len(text) + len(keep)


total = 0
for v in allocating(3000):
    total += v
print(total)


def big_then_small():
    a, b, c = 1, 2, 3
    # A big allocation in the middle of the frame's life.
    big = list(range(6000))
    yield a + b + c + len(big)
    big = None
    yield a * b * c


print(list(big_then_small()))


def unpacking(pairs):
    for pair in pairs:
        a, b = pair
        (x, *rest) = [a, b, a + b]
        yield a * b + x + len(rest)


print(list(unpacking([(1, 2), (3, 4), (5, 6)])))


def ranges():
    t = 0
    for i in range(10, 0, -3):
        for j in range(i):
            t += j
        yield t


print(list(ranges()))


def risky(n):
    for i in range(n):
        try:
            if i % 3 == 0:
                raise ValueError(i)
            yield i
        except ValueError as e:
            yield -e.args[0]
        finally:
            pass


print(list(risky(7)))


def failing():
    yield 1
    raise KeyError("boom")


try:
    for v in failing():
        print("got", v)
except KeyError as e:
    print("caught", e)


def handler_across_yield():
    try:
        raise RuntimeError("inside")
    except RuntimeError as e:
        yield str(e)
        yield str(e) + " again"


print(list(handler_across_yield()))


def inner(n):
    for i in range(n):
        yield i * i
    return "done"


def outer(n):
    result = yield from inner(n)
    yield result
    for v in inner(2):
        yield -v


print(list(outer(4)))


def echo():
    received = []
    while True:
        x = yield len(received)
        if x is None:
            break
        received.append(x)
    yield received


g = echo()
print(next(g), g.send("a"), g.send("b"), g.send(None))


def nested(n):
    def evens(it):
        for x in it:
            if x % 2 == 0:
                yield x

    def numbers(m):
        i = 0
        while i < m:
            yield i
            i += 1

    for x in evens(numbers(n)):
        yield x * 10


print(sum(nested(50)), list(nested(9)))
print(sum(x * 2 for x in range(100)), any(x > 5 for x in range(10)), all(x < 5 for x in range(10)))
print(max(double(x) for x in range(7)), sorted(x % 4 for x in range(9)))


def method_gen(points):
    for p in points:
        yield p.norm1()


print(list(method_gen([Point(1, 2), Point(-3, 4)])))


def handled_then_not():
    # Suspends while handling an exception, then yields again after the handler ends: the
    # exception must not come back when it resumes.
    try:
        raise ValueError("a")
    except ValueError:
        yield 1
    yield 2
    try:
        raise
    except RuntimeError:
        yield "no active exception"
    except ValueError:
        yield "stale exception"


print(list(handled_then_not()))
out = []
for v in handled_then_not():
    out.append(v)
print(out)
