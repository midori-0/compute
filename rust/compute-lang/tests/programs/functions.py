# Functions, closures, generators.
def greet(name, greeting="Hello", *rest, sep=", ", **extra):
    return greeting + sep + name + str(rest) + str(sorted(extra.items()))

print(greet("Ann"))
print(greet("Bob", "Hi", 1, 2, sep="; ", x=1, a=2))
print(greet(*["Cy", "Yo"], **{"sep": "-"}))

def counter():
    count = 0
    def inc(step=1):
        nonlocal count
        count += step
        return count
    return inc

c = counter()
c()
c(5)
print(c())

adders = [lambda x, n=n: x + n for n in range(3)]
print([f(10) for f in adders])

def fib():
    a, b = 0, 1
    while True:
        yield a
        a, b = b, a + b

gen = fib()
print([next(gen) for _ in range(10)])

def take(n, it):
    for i, x in enumerate(it):
        if i >= n:
            return
        yield x

print(list(take(5, fib())))

def delegate():
    result = yield from inner()
    yield "inner returned " + str(result)

def inner():
    yield 1
    yield 2
    return 3

print(list(delegate()))

def echo():
    received = []
    while True:
        value = yield len(received)
        if value is None:
            break
        received.append(value)
    yield received

e = echo()
print(next(e), e.send("a"), e.send("b"), e.send(None))

def gen_with_finally():
    try:
        yield 1
        yield 2
    finally:
        print("generator cleanup")

for v in gen_with_finally():
    print("got", v)

g = (x * 2 for x in range(3))
print(next(g), list(g), list(g))

def recursive(n):
    return 1 if n <= 1 else n * recursive(n - 1)

print(recursive(10), recursive(20))

total = 0
def add_global(v):
    global total
    total += v

add_global(4)
add_global(6)
print(total)

def outer():
    x = "outer"
    def middle():
        def inner():
            return x
        return inner()
    return middle()

print(outer())

def kwonly(a, *, b, c=3):
    return (a, b, c)

print(kwonly(1, b=2), kwonly(a=1, b=2, c=4))

def default_list(item, items=None):
    if items is None:
        items = []
    items.append(item)
    return items

print(default_list(1), default_list(2))
print((lambda *a, **k: (a, k))(1, 2, z=3))

def gen_exprs():
    yield from range(3)
    yield from "ab"

print(list(gen_exprs()))
squares = {n: n * n for n in range(5)}
if (big := max(squares.values())) > 10:
    print("big", big)
print(sum(map(lambda p: p[0] * p[1], zip([1, 2, 3], [4, 5, 6]))))
print(list(zip(*[(1, "a"), (2, "b")])))
