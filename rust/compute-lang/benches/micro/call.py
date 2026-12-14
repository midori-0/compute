def g(x):
    return x
def f():
    for i in range(300000):
        g(i)
f()
