# Numbers, strings and basic control flow.
print(1 + 2 * 3, 7 // 2, -7 // 2, 7 % 3, -7 % 3, 7 / 2, 2 ** 10, 2 ** -1)
print(10 / 4, 1e16, 1.5e-5, 0.1 + 0.2, 3.0, -0.0, 1 / 3)
print(int("42") + int(" -7 "), float("2.5"), int(3.9), int(-3.9), round(2.5), round(3.5), round(2.675, 2))
print(abs(-5), abs(-2.5), divmod(17, 5), divmod(-17, 5), pow(3, 4), pow(3, 4, 5))
print(1 < 2 < 3, 1 < 3 < 2, 3 > 2 >= 2, 1 == 1.0, "a" < "b", (1, 2) < (1, 3), [1, 2] == [1, 2])
print(True + True, True and 0, None or "x", not [], not [0])
print(5 & 3, 5 | 3, 5 ^ 3, ~5, 1 << 10, 1024 >> 3, -1 >> 5)
print(hex(255), oct(8), bin(5), hex(-255), chr(65), ord("A"))
x = 10
x += 5
x *= 2
x -= 1
x //= 4
print(x)
s = "Hello, World"
print(s.upper(), s.lower(), s[0], s[-1], s[1:5], s[::2], s[::-1], len(s))
print(s.split(", "), "a b  c".split(), "-".join(["a", "b", "c"]), s.replace("l", "L"))
print(s.find("o"), s.rfind("o"), s.count("l"), s.startswith("Hell"), s.endswith(("x", "ld")))
print("  pad  ".strip(), "xxhixx".strip("x"), "abc".center(9, "*"), "7".zfill(3), "-7".zfill(4))
print("a,b,,c".split(","), "a b c".split(maxsplit=1), "a\nb\n".splitlines(), "k=v=w".partition("="))
print("abc" * 3, "ab" in "cabd", "z" not in "abc", "title case words".title(), "MiXeD".swapcase())
print(str(123), str(1.5), str(None), str(True), repr("it's"), repr('a"b'), repr("q'\""))
for i in range(3):
    if i == 1:
        continue
    print("i", i)
n = 0
while True:
    n += 1
    if n >= 4:
        break
else:
    print("not printed")
print("n", n)
for i in range(2):
    pass
else:
    print("for-else ran")
total = 0
for i in range(10, 0, -3):
    total += i
print(total, list(range(5)), list(range(2, 8, 2)), list(range(5, 0, -2)), len(range(0, 10, 3)))
print(isinstance(1, int), isinstance(True, int), isinstance(1.0, (int, str)), type(1) is int, type("s").__name__)
print(max(3, 1, 2), min([4, 2, 8]), sum([1, 2, 3]), sum([1.5, 2]), any([0, 0, 1]), all([1, 2, 0]))
print(sorted([3, 1, 2]), sorted("bca", reverse=True), list(reversed([1, 2, 3])), list(zip([1, 2], "ab")))
print(list(enumerate("ab", 1)), list(map(str, [1, 2])), list(filter(None, [0, 1, 2, ""])))
