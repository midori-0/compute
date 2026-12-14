local function main()
    local data = {}
    for i = 0, 200000 - 1 do
        data[#data + 1] = (i * 7919) % 10007
    end
    table.sort(data)
    local evens = {}
    for _, x in ipairs(data) do
        if x % 2 == 0 then
            evens[#evens + 1] = x
        end
    end
    local squares = {}
    for _, x in ipairs(evens) do
        squares[#squares + 1] = x * x
    end
    local total = 0
    for _, x in ipairs(squares) do
        total = total + x
    end
    -- list(zip(data, data[1:]))
    local pairs_ = {}
    for i = 1, #data - 1 do
        pairs_[#pairs_ + 1] = {data[i], data[i + 1]}
    end
    local rising = 0
    for _, p in ipairs(pairs_) do
        local a, b = p[1], p[2]
        if b > a then
            rising = rising + 1
        end
    end
    local nested = {}
    for i = 0, 10000 - 1 do
        local row = {}
        for j = 0, 9 do
            row[#row + 1] = j
        end
        nested[#nested + 1] = row
    end
    local flat = 0
    for _, row in ipairs(nested) do
        flat = flat + #row
    end
    local hi, lo = data[1], data[1]
    for _, x in ipairs(data) do
        if x > hi then hi = x end
        if x < lo then lo = x end
    end
    return total, rising, flat, hi, lo
end
print(string.format("(%d, %d, %d, %d, %d)", main()))
