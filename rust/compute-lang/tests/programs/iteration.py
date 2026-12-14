# Iterators, generators and the iteration protocol.
d = {"one": 1, "two": 2, "three": 3}
print([k for k in d], [v for v in d.values()], [kv for kv in d.items()])
print(list(zip(range(3), "abc", [True, False, None])), list(zip()), list(zip([1, 2, 3], "ab")))
it = iter([1, 2, 3])
print(next(it), list(it), next(it, "done"))

def count_up(limit):
    n = 0
    while n < limit:
        yield n
        n += 1
    return "finished"

print(list(count_up(4)), sum(count_up(5)), max(count_up(3)), sorted(count_up(3), reverse=True))
print(list(enumerate(count_up(3))), list(zip(count_up(2), count_up(5))), dict(zip("ab", count_up(2))))
print(list(map(lambda a, b: a * b, [1, 2, 3], count_up(5))), list(filter(lambda v: v % 2, count_up(6))))
print(any(v > 2 for v in count_up(5)), all(v < 10 for v in count_up(5)), 3 in count_up(5), 9 in count_up(5))
first, second, *others = count_up(5)
print(first, second, others)
print(tuple(count_up(3)), set(count_up(3)) == {0, 1, 2}, "-".join(str(v) for v in count_up(4)))
print(list(reversed(range(4))), list(reversed("abc")), list(range(10))[::3], list(range(10, 0, -4)))

def pipeline():
    numbers = (n for n in range(20))
    evens = (n for n in numbers if n % 2 == 0)
    squared = (n * n for n in evens)
    return list(squared)[:5]

print(pipeline())

class Tree:
    def __init__(self, value, *children):
        self.value = value
        self.children = children

    def __iter__(self):
        yield self.value
        for c in self.children:
            yield from c

tree = Tree(1, Tree(2, Tree(4)), Tree(3))
print(list(tree), sum(tree))

def accumulate():
    total = 0
    while True:
        received = yield total
        if received is None:
            return total
        total += received

acc = accumulate()
next(acc)
for v in [5, 10, 20]:
    print(acc.send(v), end=" ")
print()
gen = count_up(2)
print(list(gen), list(gen))
words = "the quick brown fox jumps over the lazy dog".split()
lengths = {}
for w in words:
    lengths.setdefault(len(w), []).append(w)
print(lengths, sorted(words, key=lambda w: (len(w), w))[:4])
matrix = [[1, 2, 3], [4, 5, 6]]
print([list(row) for row in zip(*matrix)], [x for row in matrix for x in row if x > 2])
