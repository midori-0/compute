# Classes whose `__init__` only stores its parameters into fields are built without
# running `__init__` as a frame. Everything observable must stay the same, for those and
# for the ones that just miss the pattern.


class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


class Swapped:
    # Stores out of parameter order, and a field only a method sets.
    def __init__(self, a, b):
        self.second = b
        self.first = a

    def mark(self):
        self.extra = self.first + self.second


class WithDefault:
    def __init__(self, a, b=10):
        self.a = a
        self.b = b


class Twice:
    # The same parameter stored into two fields: not the simple pattern.
    def __init__(self, a):
        self.p = a
        self.q = a


class Busy:
    # Does more than store parameters.
    def __init__(self, a):
        self.a = a
        print("busy", a)


class Prop:
    def __init__(self, v):
        self.v = v

    @property
    def double(self):
        return self.v * 2


class Base:
    def __init__(self, name, size):
        self.name = name
        self.size = size


class Derived(Base):
    def describe(self):
        return self.name + ":" + str(self.size)


points = [Point(i, -i) for i in range(5)]
print([(p.x, p.y) for p in points], type(points[0]) is Point, isinstance(points[1], Point))

s = Swapped("a", "b")
print(s.first, s.second)
try:
    print(s.extra)
except AttributeError as e:
    print("AttributeError")
s.mark()
print(s.extra)

print(WithDefault(1).b, WithDefault(1, 2).b, WithDefault(a=3).a)
t = Twice(7)
print(t.p, t.q)
b = Busy(5)
print(b.a, Prop(4).double, Derived("box", 3).describe())

# Replacing `__init__` changes what calling the class does.
def other_init(self, x, y):
    self.x = x * 100
    self.y = y * 100


before = Point(1, 2)
Point.__init__ = other_init
after = Point(1, 2)
print(before.x, before.y, after.x, after.y)

# Many instances: the collector runs while they are built this way, and keeps them.
keep = []
total = 0
for i in range(30000):
    p = Swapped([i], str(i))
    if i % 1000 == 0:
        keep.append(p)
    total += len(p.first) + len(p.second)
print(total, len(keep), keep[-1].first, keep[-1].second)


def unbound_argument():
    try:
        return Swapped(missing, 1)
    except UnboundLocalError:
        return "UnboundLocalError"
    missing = 0


print(unbound_argument())
