g = 1
def f():
    global g
    for i in range(300000):
        g = i
f()
