class A:
    def m(self, x):
        return x
def f():
    a = A()
    for i in range(300000):
        a.m(i)
f()
