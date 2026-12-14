def numbers(n):
    i = 0
    while i < n:
        yield i
        i += 1

def evens(it):
    for x in it:
        if x % 2 == 0:
            yield x

def main():
    total = 0
    for x in evens(numbers(1000000)):
        total += x
    return total, sum(x * 2 for x in range(500000))
print(main())
