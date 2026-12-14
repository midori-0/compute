def f():
    d = {"a": 1}
    for i in range(300000):
        d["a"]
f()
