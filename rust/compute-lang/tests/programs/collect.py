# sum/list/tuple/any/all consuming generators.


def gen(n):
    for i in range(n):
        yield i


print(sum(gen(10)), sum(gen(10), 5), sum(gen(0)), sum(gen(3), 0.5))
print(sum(x / 2 for x in range(5)), sum((x for x in [1, 2.5, 3]), 1))
print(list(gen(5)), tuple(gen(4)), list(gen(0)), tuple(x * x for x in range(3)))


class V:
    def __init__(self, v):
        self.v = v

    def __add__(self, other):
        return V(self.v + (other.v if isinstance(other, V) else other))

    def __radd__(self, other):
        return V(other + self.v)


print(sum(V(i) for i in range(4)).v, sum((V(i) for i in range(4)), V(10)).v)
print(sum(x for x in ["a", "b"]) if False else sum(len(s) for s in ["ab", "c"]))
print(sum(2**40 for _ in range(10000)))

g = gen(10)
print(any(x > 3 for x in g), next(g), list(g))
g = gen(10)
print(all(x < 3 for x in g), next(g))
print(any(gen(0)), all(gen(0)), any(x for x in [0, "", None]), all(x for x in [1, "a"]))


class Truth:
    def __init__(self, t):
        self.t = t

    def __bool__(self):
        return self.t


print(any(Truth(i == 2) for i in range(5)), all(Truth(i < 9) for i in range(5)))

g = gen(3)
list(g)
print(sum(g), list(g), any(g), all(g))


def failing():
    yield 1
    yield 2
    raise ValueError("boom")


try:
    sum(failing())
except ValueError as e:
    print("caught", e)

try:
    list(failing())
except ValueError as e:
    print("caught", e)


def outer():
    yield 0
    yield from gen(3)
    yield from [10, 20]
    try:
        yield 100
    finally:
        print("finally ran")


print(sum(outer()), list(outer()))


def recursive():
    yield 1
    yield sum(recursive_inner())


def recursive_inner():
    yield 2
    yield 3


print(list(recursive()))


def self_ref():
    yield 1
    yield list(it)


it = self_ref()
try:
    print(list(it))
except ValueError as e:
    print("ValueError", e)

values = []
def produce():
    for i in range(3):
        x = yield i
        values.append(x)
print(list(produce()), values)
