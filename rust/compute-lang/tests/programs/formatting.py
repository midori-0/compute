# f-strings, format specs, str.format and % formatting.
name = "Ada"
n = 42
pi = 3.14159265
print(f"{name} has {n} items", f"{n:5d}|{n:<5}|{n:^5}|{n:>5}|", f"{n:05d}", f"{n:+d}", f"{n:x} {n:X} {n:o} {n:b} {n:#x}")
print(f"{pi:.2f} {pi:10.3f} {pi:e} {pi:.3g} {1234567.891:,.2f} {0.256:.1%} {1e-7:g} {123456789:,}")
print(f"{name!r} {name:>6} {name:*<6} {'x':^7}|", f"{{literal}}", f"{n=}", f"{pi = :.1f}")
w = 8
print(f"{n:{w}}|{pi:{w}.{2}f}|", f"{'nested':{'>'}{10}}")
print("{} and {}".format("a", "b"), "{1}{0}".format("x", "y"), "{name}:{n:03}".format(name="k", n=7), "{:>4}|".format(5))
print("{0[1]} {1.__name__}".format([1, 2], int))
print("%s is %d years, %.2f%%" % ("Bob", 30, 99.5), "%5s|%-5s|%05d" % ("a", "b", 42), "%(x)s-%(y)r" % {"x": 1, "y": "z"})
print(format(255, "x"), format(3.5, "08.2f"), format("s", ">3"), str(12.0), str(1/3), repr(1e100), 2.5e-10)
print(f"{True} {None} {[1, 'a']} {(1,)} {{'k': 1}}", f"{3.0} {-0.5:.0f} {1.5:.0f} {2.5:.0f}")
print(f"{12345.6789:.2e} {0.0001:f} {100.0:g} {1e20:g} {-1.5:+.1f} {7:>+5}")
print("tab\tsep", "quote\"s", 'single\'s', "back\\slash", "\x41é\N{BULLET}" if False else "\x41é")
