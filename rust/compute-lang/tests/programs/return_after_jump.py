# A function whose last statement returns from inside a branch or loop still returns
# None when that branch isn't taken.
def first_if(k):
    if k:
        return "if"


def first_while(k):
    while k:
        return "while"


def first_for(items):
    for item in items:
        return item


def nested(a, b):
    if a:
        if b:
            return "both"


print(first_if(0), first_if(1))
print(first_while(0), first_while(1))
print(first_for([]), first_for([5]))
print(nested(1, 0), nested(1, 1), nested(0, 1))
print((lambda: None)())
