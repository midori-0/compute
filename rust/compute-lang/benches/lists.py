def main():
    data = [(i * 7919) % 10007 for i in range(200000)]
    data.sort()
    evens = [x for x in data if x % 2 == 0]
    squares = [x * x for x in evens]
    total = sum(squares)
    pairs = list(zip(data, data[1:]))
    rising = 0
    for a, b in pairs:
        if b > a:
            rising += 1
    nested = [[j for j in range(10)] for i in range(10000)]
    flat = 0
    for row in nested:
        flat += len(row)
    return total, rising, flat, max(data), min(data)
print(main())
