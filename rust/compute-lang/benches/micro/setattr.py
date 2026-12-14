class A:
    def __init__(self):
        self.x = 1
def f():
    a = A()
    for i in range(300000):
        a.x = i
f()
