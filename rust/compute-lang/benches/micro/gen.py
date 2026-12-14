def g(n):
    i = 0
    while i < n:
        yield i
        i += 1
def f():
    for x in g(300000):
        pass
f()
