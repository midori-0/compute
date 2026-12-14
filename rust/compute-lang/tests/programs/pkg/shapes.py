import math

PI_ROUNDED = round(math.pi, 2)

class Circle:
    def __init__(self, r):
        self.r = r

    def area(self):
        return math.pi * self.r ** 2

def describe(shape):
    return f"{type(shape).__name__} with area {shape.area():.2f}"
