# Scoping rules, closures in loops, class bodies.
x = "global"

def read_global():
    return x

def shadow():
    x = "local"
    return x

print(read_global(), shadow(), x)

def make_counters():
    counters = []
    for i in range(3):
        def counter(i=i):
            return i
        counters.append(counter)
    return [c() for c in counters]

print(make_counters())

def late_binding():
    fs = [lambda: i for i in range(3)]
    return [f() for f in fs]

print(late_binding())

class Config:
    defaults = {"a": 1}
    keys = list(defaults)
    doubled = [k * 2 for k in ["x", "y"]]

print(Config.keys, Config.doubled)

def outer():
    value = 1
    def change():
        nonlocal value
        value += 1
    change()
    change()
    return value

print(outer())

def unbound():
    try:
        print(y)
        y = 1
    except UnboundLocalError as e:
        print("UnboundLocalError")

unbound()

def generator_scope():
    total = 0
    data = [1, 2, 3]
    squares = [v * v for v in data]
    return sum(squares) + total

print(generator_scope())
i = "outer i"
[i for i in range(3)]
print(i)

def deep(n):
    def level(k):
        if k == 0:
            return n
        return level(k - 1)
    return level(5)

print(deep("bottom"))
funcs = {}
for name in ["a", "b"]:
    funcs[name] = lambda name=name: name.upper()
print(funcs["a"](), funcs["b"]())

def kw_defaults(*, sep=", ", end="."):
    return sep.join(["x", "y"]) + end

print(kw_defaults(), kw_defaults(end="!"))
