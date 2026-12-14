# `for` loops over dicts, sets and their views, including entries deleted before or
# during iteration and size changes, which must raise as in CPython.

d = {}
for i in range(20):
    d["k" + str(i)] = i * i
for i in range(0, 20, 4):
    del d["k" + str(i)]
keys = []
for k in d:
    keys.append(k)
print(keys)
print([v for v in d.values()], sum(d.values()))
print([kv for kv in d.items()][:3])

s = {3, 1, 4, 1, 5, 9, 2, 6}
s.discard(4)
total = 0
for x in s:
    total += x
print(total, len(s), sorted(s))

try:
    for k in d:
        d["new" + k] = 0
except RuntimeError as e:
    print("RuntimeError:", e)

try:
    for k in d:
        if k == "k5":
            del d[k]
except RuntimeError as e:
    print("RuntimeError:", e)

try:
    for x in s:
        s.add(x + 100)
except RuntimeError as e:
    print("RuntimeError:", e)

# Replacing values while iterating is allowed (the size doesn't change).
for k in d:
    d[k] = -1
print(sorted(set(d.values())), len(d))

it = iter({"a": 1, "b": 2})
print(next(it), next(it))
try:
    next(it)
except StopIteration:
    print("StopIteration")
empty = {}
print([k for k in empty], [v for v in empty.values()])
nested = {"x": {"y": 1}, "z": {}}
print([(k, [kk for kk in v]) for k, v in nested.items()])

# A lookup followed by a store of the same key (`d[k] = d.get(k, 0) + 1`), when the dict
# changed in between: grown (entries move), the key deleted and added again, another
# dict with the same key, and equal keys that are different objects.
d = {"a": 1, "b": 2}
x = d.get("a", 0)
for i in range(50):
    d["g" + str(i)] = i
d["a"] = x + 10
x = d.get("b", 0)
del d["b"]
d["c"] = 3
d["b"] = x + 20
other = {"a": 100}
y = other.get("a", 0)
d["a"] = d["a"] + 1
other["a"] = y + 1
long1 = "longer key " + str(7)
long2 = "longer key 7"
e = {long1: 1}
z = e.get(long2, 0)
e[long2] = z + 1
print(d["a"], d["b"], d["c"], len(d), list(d)[:3], other, e)
counts = {}
for w in "a b a c b a d a".split():
    counts[w] = counts.get(w, 0) + 1
    if counts[w] == 2:
        del counts[w]
        counts[w] = 2
print(counts)
