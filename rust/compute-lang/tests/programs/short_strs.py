# Strs of up to six ASCII characters (and no NUL) are stored inline, not in the heap. The
# same text must behave the same however it was built, on both sides of that boundary.

samples = ["", "a", "ab", "abcde", "abcdef", "abcdefg", "a\0", "\0", "é", "日本", "abcdé",
           "     ", "k99999", "k100000"]

for s in samples:
    print(repr(s), len(s), s.upper(), s[::-1], s * 2, s + "!", bool(s))

# Equal texts built in different ways are equal, hash alike, and are one dict/set key.
built = [
    "ab" + "cdef",
    "".join(["a", "b", "c", "d", "e", "f"]),
    "abcdefg"[:6],
    "ABCDEF".lower(),
    f"{'abc'}{'def'}",
    "%s%s" % ("abc", "def"),
    "abc" * 2 if False else "abcdef",
    str("abcdef"),
    "-abcdef-".strip("-"),
    "abcdef".replace("z", "y"),
]
for b in built:
    print(b == "abcdef", hash(b) == hash("abcdef"), b in {"abcdef": 1}, b in {"abcdef"})
d = {}
for b in built:
    d[b] = d.get(b, 0) + 1
print(d)

# Boundary: six characters is the last inline length, seven the first heap one.
for n in range(4, 9):
    s = "x" * n
    t = "".join(["x"] * n)
    u = s[:-1] + "x"
    print(n, s == t == u, len({s, t, u}), sorted([s, t, u, "x" * (n - 1)]))

# NUL and non-ASCII characters keep short texts in the heap; they still compare right.
for s, t in [("a\0b", "a" + "\0" + "b"), ("é", "é"), ("é", chr(233)), ("ab", "a\0b")]:
    print(repr(s), repr(t), s == t, s < t, s > t, len(s), len(t))

# Ints to strs, around the six-character boundary.
for i in [0, 7, -7, 99999, 999999, 1000000, -99999, -100000, 123456789]:
    s = str(i)
    print(s, len(s), s == f"{i}", int(s) == i, s + s)

# Iterating and indexing yield one-character strs.
word = "héllo, wörld\0!"
chars = [c for c in word]
print(chars, word[1], word[-1], word[7:12], "".join(chars) == word)
print([ord(c) for c in "az\0é"], [chr(x) for x in [97, 0, 233, 26085]])

# Comparisons and sorting mix short and long strs.
words = ["pear", "apple", "fig", "banana", "kiwi", "applesauce", "a", "", "Apple", "zz"]
print(sorted(words), max(words), min(words))
print(sorted(words, key=len), sorted(words, reverse=True))
print("app" < "apple" < "applesauce", "b" > "abcdefgh", "abc" <= "abc", "abc" != "abd")

# Methods on short and long receivers and arguments.
s = "a,b,,c"
print(s.split(","), s.split(",", 1), s.rsplit(",", 1), s.partition(","), s.count(","))
print("abc".find("c"), "abc".index("b"), "abc".startswith("ab"), "abcdefgh".endswith("gh"))
print("  hi ".strip(), "hi".center(6, "*"), "hi".ljust(4) + "|", "7".zfill(3), "Ab".swapcase())
print("hello world".title(), "x".join(["1", "2", "3"]), "-".join([]), ",".join(["only"]))
print("abc".encode(), b"abc".decode() == "abc", "12".isdigit(), "ab1".isalnum(), "  ".isspace())
print("{}-{}".format("a", "bcdefgh"), "%5s|%-3s|" % ("ab", "c"), f"{'x':>4}{'yz':^5}|")

# Short strs as attribute names, keyword arguments and dict keys in data structures.
class P:
    def __init__(self, a, bcdefg, hijklmn):
        self.a = a
        self.bcdefg = bcdefg
        self.hijklmn = hijklmn


p = P(hijklmn=3, a=1, bcdefg=2)
setattr(p, "bcd" + "efg", 20)
print(p.a, p.bcdefg, p.hijklmn, getattr(p, "a" + "") + getattr(p, "hijk" + "lmn"))
counts = {}
for w in "the cat and the hat and the bat".split():
    counts[w] = counts.get(w, 0) + 1
print(counts, sorted(counts.items(), key=lambda kv: (-kv[1], kv[0])))
print(isinstance("ab", str), type("ab") is str, type("ab" * 4) is str, str is type(""))

# Comparisons as the interpreter's fast paths see them (in conditions and loops).
pairs = [("ab", "abc"), ("abc", "abd"), ("b", "abcdef"), ("", "a"), ("Z", "a"), ("a", "a"),
         ("abcdef", "abcdeg"), ("abcdef", "abcdefg"), ("~", "}"), (" ", "!")]
for x, y in pairs:
    flags = []
    if x < y:
        flags.append("<")
    if x <= y:
        flags.append("<=")
    if x > y:
        flags.append(">")
    if x >= y:
        flags.append(">=")
    if x == y:
        flags.append("==")
    if x != y:
        flags.append("!=")
    print(repr(x), repr(y), flags)

# str() and f-strings of ints, in a loop, around the boundaries.
texts = [str(i) + "|" + f"{i}" for i in [-100000, -99999, -1, 0, 9, 999999, 1000000]]
print(texts)

# Dict stores: new keys into spare room, after deletions, through growth, and keys that
# are equal without being the same value.
d = {}
for i in range(40):
    d["k" + str(i)] = i
for i in range(0, 40, 3):
    del d["k" + str(i)]
for i in range(30, 50):
    d["k" + str(i)] = -i
d[1] = "one"
d[True] = "true"
d[1.0] = "float"
d[2] = "two"
d["abcdefgh"] = "long"
d["abcdefg" + "h"] = "long again"
print(len(d), d[1], d["k31"], d["k1"], d["abcdefgh"], list(d)[:5], list(d)[-4:])
