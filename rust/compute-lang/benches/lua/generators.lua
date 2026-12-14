-- Generators as coroutines, Lua's equivalent.
local function numbers(n)
    return coroutine.wrap(function()
        local i = 0
        while i < n do
            coroutine.yield(i)
            i = i + 1
        end
    end)
end

local function evens(it)
    return coroutine.wrap(function()
        for x in it do
            if x % 2 == 0 then
                coroutine.yield(x)
            end
        end
    end)
end

local function main()
    local total = 0
    for x in evens(numbers(1000000)) do
        total = total + x
    end
    -- sum(x * 2 for x in range(500000))
    local gen = coroutine.wrap(function()
        for x = 0, 500000 - 1 do
            coroutine.yield(x * 2)
        end
    end)
    local s = 0
    for v in gen do
        s = s + v
    end
    return total, s
end
print(string.format("(%d, %d)", main()))
