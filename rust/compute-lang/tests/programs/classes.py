# Classes, inheritance and special methods.
class Vector:
    dims: int = 2

    def __init__(self, x, y):
        self.x = x
        self.y = y

    def __add__(self, other):
        return Vector(self.x + other.x, self.y + other.y)

    def __mul__(self, k):
        return Vector(self.x * k, self.y * k)

    def __rmul__(self, k):
        return self * k

    def __eq__(self, other):
        return isinstance(other, Vector) and self.x == other.x and self.y == other.y

    def __repr__(self):
        return f"Vector({self.x}, {self.y})"

    def __len__(self):
        return 2

    def __iter__(self):
        yield self.x
        yield self.y

    def __getitem__(self, i):
        return (self.x, self.y)[i]

    def __neg__(self):
        return Vector(-self.x, -self.y)

    def __bool__(self):
        return self.x != 0 or self.y != 0

v = Vector(1, 2) + Vector(3, 4)
print(v, v * 2, 3 * v, -v, v == Vector(4, 6), v != Vector(4, 6), len(v), list(v), v[1])
print(bool(Vector(0, 0)), bool(v), Vector.dims, v.dims, [Vector(1, 1)], {"k": v}, (v,))
print(str(v), repr(v), f"{v}", f"{v!r}", "%s" % (v,))
x, y = v
print(x, y, Vector(1, 2) in [Vector(0, 0), Vector(1, 2)], [Vector(1, 2)].index(Vector(1, 2)))

class Animal:
    sound = "..."

    def __init__(self, name):
        self.name = name

    def speak(self):
        return f"{self.name} says {self.sound}"

    def __str__(self):
        return f"<{type(self).__name__} {self.name}>"

class Dog(Animal):
    sound = "woof"

    def __init__(self, name, tricks=()):
        super().__init__(name)
        self.tricks = list(tricks)

    def speak(self):
        return super().speak() + "!"

class Puppy(Dog):
    def speak(self):
        return super().speak().upper()

for a in [Animal("generic"), Dog("rex", ["sit"]), Puppy("bit")]:
    print(a.speak(), str(a), isinstance(a, Animal), isinstance(a, Dog), type(a).__name__)
print(issubclass(Puppy, Animal), issubclass(Animal, Dog), Dog("d").tricks)

class Temperature:
    def __init__(self, celsius):
        self._celsius = celsius

    @property
    def fahrenheit(self):
        return self._celsius * 9 / 5 + 32

    @fahrenheit.setter
    def fahrenheit(self, value):
        self._celsius = (value - 32) * 5 / 9

    @staticmethod
    def describe():
        return "temperature"

    @classmethod
    def freezing(cls):
        return cls(0)

t = Temperature(100)
print(t.fahrenheit)
t.fahrenheit = 32
print(t._celsius, Temperature.describe(), t.describe(), Temperature.freezing().fahrenheit)

class Stack:
    def __init__(self):
        self.items = []

    def push(self, item):
        self.items.append(item)
        return self

    def __len__(self):
        return len(self.items)

    def __contains__(self, item):
        return item in self.items

    def __call__(self, n):
        return self.items[-n:]

s = Stack().push(1).push(2).push(3)
print(len(s), 2 in s, 9 in s, s(2), bool(Stack()), bool(s))

class Ordered:
    def __init__(self, v):
        self.v = v

    def __lt__(self, other):
        return self.v < other.v

    def __repr__(self):
        return f"O{self.v}"

items = [Ordered(3), Ordered(1), Ordered(2)]
print(sorted(items), min(items), max(items), Ordered(1) < Ordered(2), Ordered(5) > Ordered(2))

class Managed:
    def __init__(self, name):
        self.name = name

    def __enter__(self):
        print("enter", self.name)
        return self

    def __exit__(self, exc_type, exc, tb):
        print("exit", self.name, exc_type.__name__ if exc_type else None)
        return exc_type is ValueError

with Managed("a") as m, Managed("b"):
    print("body", m.name)
with Managed("suppress"):
    raise ValueError("hidden")
print("after suppressed")
try:
    with Managed("propagate"):
        raise KeyError("k")
except KeyError as e:
    print("caught", repr(e))

class Countdown:
    def __init__(self, n):
        self.n = n

    def __iter__(self):
        return self

    def __next__(self):
        if self.n <= 0:
            raise StopIteration
        self.n -= 1
        return self.n + 1

print(list(Countdown(3)), [x for x in Countdown(2)], sum(Countdown(4)))

class Base:
    def __init__(self):
        self.calls = ["base"]

class Mixin(Base):
    def __init__(self):
        super().__init__()
        self.calls.append("mixin")

print(Mixin().calls)
