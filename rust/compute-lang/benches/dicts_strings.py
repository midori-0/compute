def main():
    counts = {}
    words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"]
    for i in range(400000):
        w = words[i % 6]
        counts[w] = counts.get(w, 0) + 1
    keys = {}
    for i in range(100000):
        keys["k" + str(i)] = i
    total = 0
    for k in keys:
        total += keys[k]
    parts = []
    for i in range(50000):
        parts.append(f"{i}:{i * 2}")
    s = ",".join(parts)
    return counts["gamma"], total, len(s)
print(main())
