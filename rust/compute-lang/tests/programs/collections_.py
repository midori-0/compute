# Lists, tuples, dicts and sets.
a = [3, 1, 2]
a.append(5)
a.extend([7, 8])
a.insert(0, 9)
print(a, a.pop(), a.pop(0), a)
a.remove(1)
a.sort()
print(a, a.index(5), a.count(2), a[1:3], a[-2:], a[::-1])
a.reverse()
print(a)
a[1:3] = [10, 20, 30]
print(a)
del a[0]
del a[1:3]
print(a, len(a), 30 in a, 99 in a)
b = a.copy()
b.clear()
print(a, b, [1, 2] + [3], [0] * 3, [[1, 2], [3]])
t = (1, 2, 3)
print(t, t[1], t[-1], t[:2], len(t), (1,), (), t + (4,), t * 2, t.index(2), t.count(3))
x, y, z = t
first, *rest = [1, 2, 3, 4]
*init, last = "abcd"
p, (q, r) = 1, (2, 3)
print(x, y, z, first, rest, init, last, p, q, r)
a, b = 1, 2
a, b = b, a
print(a, b)
d = {"a": 1, "b": 2}
d["c"] = 3
d["a"] = 10
print(d, d["b"], d.get("z"), d.get("z", 0), len(d), "a" in d, "z" in d)
print(list(d.keys()), list(d.values()), list(d.items()))
for k, v in d.items():
    print(k, v)
print(d.pop("b"), d, d.setdefault("e", 5), d)
del d["e"]
d.update({"f": 6}, g=7)
print(d, dict(a=1, b=2), dict([("x", 1)]), {**d, "h": 8})
print({k: v * 2 for k, v in d.items() if v > 5})
counts = {}
for ch in "mississippi":
    counts[ch] = counts.get(ch, 0) + 1
print(counts)
s = {3, 1, 2}
s.add(4)
s.discard(1)
print(sorted(s), 2 in s, len(s), sorted(s | {9}), sorted(s & {2, 3, 7}), sorted(s - {2}), sorted({1, 2} ^ {2, 3}))
print(sorted({x % 3 for x in range(10)}), set() == set(), {1, 2} <= {1, 2, 3}, {1}.issubset([1, 2]))
nested = [[i * j for j in range(3)] for i in range(3)]
print(nested, [x for row in nested for x in row if x % 2 == 0])
print(list(x * x for x in range(4)), sum(x for x in range(5)), max(len(w) for w in ["a", "abc", "ab"]))
m = [1, 2, 3]
m[0] = m
print(m)
print([1, [2, (3, {"k": [4]})]], {(1, 2): "tuple key", 1.0: "float", None: "none"})
print(sorted(["banana", "Apple", "cherry"], key=str.lower), sorted([(2, "b"), (1, "z"), (2, "a")]))
print(sorted([3, 1, 2], key=lambda v: -v), max(["aa", "b", "ccc"], key=len), min([], default="empty"))

# Sorting ints by themselves (no key): duplicates, negatives, reverse, and ints mixed
# with bools, which compare equal to 0 and 1 but must keep their order (a stable sort).
nums = [5, -1, 5, 0, 3, -7, 3, 140737488355327, -140737488355328]
print(sorted(nums), sorted(nums, reverse=True))
nums.sort(reverse=True)
print(nums)
mixed = [1, True, 0, False, 1, 0]
print(sorted(mixed), sorted(mixed, reverse=True), sorted([True, 1, False, 0]))
print(sorted([3, 1, 2], key=lambda x: -x), sorted([2.5, 1, -0.0, 0.0, 0]))
