class A:
    def __init__(self, x):
        self.x = x
def f():
    for i in range(300000):
        A(i)
f()
