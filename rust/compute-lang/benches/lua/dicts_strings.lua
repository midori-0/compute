local function main()
    local counts = {}
    local words = {"alpha", "beta", "gamma", "delta", "epsilon", "zeta"}
    for i = 0, 400000 - 1 do
        local w = words[i % 6 + 1]
        counts[w] = (counts[w] or 0) + 1
    end
    local keys = {}
    for i = 0, 100000 - 1 do
        keys["k" .. tostring(i)] = i
    end
    local total = 0
    for k in pairs(keys) do
        total = total + keys[k]
    end
    local parts = {}
    for i = 0, 50000 - 1 do
        parts[#parts + 1] = string.format("%d:%d", i, i * 2)
    end
    local s = table.concat(parts, ",")
    return counts["gamma"], total, #s
end
print(string.format("(%d, %d, %d)", main()))
