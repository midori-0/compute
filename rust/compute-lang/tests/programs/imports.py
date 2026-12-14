import math
import helper
import helper as h2
from helper import double, VALUE as V
import pkg.shapes
from pkg.shapes import Circle, describe
import pkg.shapes as shapes

print(math.sqrt(16), math.floor(2.7), math.ceil(2.1), math.pi > 3.14, math.gcd(12, 18), math.isclose(0.1 + 0.2, 0.3))
print(helper.VALUE, h2 is helper, double(21), V)
print(pkg.shapes.PI_ROUNDED, describe(Circle(1)), shapes.Circle is Circle)
try:
    import does_not_exist
except ImportError as e:
    print(type(e).__name__)
try:
    from helper import missing
except ImportError as e:
    print("ImportError:", str(e).split(" (")[0])
