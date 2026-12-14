# `for` over ranges, which run with the range held in registers.
def collect(r):
    out = []
    for i in r:
        out.append(i)
    return out

print(collect(range(5)))
print(collect(range(2, 9, 3)))
print(collect(range(10, 0, -3)))
print(collect(range(0)))
print(collect(range(5, 5)))
print(collect(range(3, 0)))
print(collect(range(-3, 3)))
big = 2 ** 47
print(collect(range(big - 3, big + 2)))
print(collect(range(big - 2, big, 1)))
print(collect(range(-big - 2, -big + 1)))
print(collect(range(big - 5, big - 1, 3)))

# break, continue, else
total = 0
for i in range(100):
    if i % 2:
        continue
    if i > 20:
        break
    total += i
else:
    total = -1
print(total)
for i in range(3):
    pass
else:
    print("else", i)

# nested, and the loop variable after the loop
pairs = 0
for i in range(4):
    for j in range(i):
        pairs += 1
print(pairs, i, j)

# a comprehension's inner loops
print([i * j for i in range(3) for j in range(i, 4)])
print({i: [j for j in range(i)] for i in range(4)})

# in a generator, suspended mid-loop
def gen(n):
    for i in range(n):
        yield i * i
g = gen(5)
print(next(g), next(g))
print(list(g))

# rebinding the loop variable or the range doesn't change the iteration
r = range(4)
for i in r:
    i = 100
    r = range(1)
print(i)

# not a range, or a range of something else
for x in [1, 2]:
    print(x)
class R:
    def __iter__(self):
        return iter([7, 8])
for x in R():
    print(x)
