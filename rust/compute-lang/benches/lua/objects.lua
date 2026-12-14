local Vec = {}
Vec.__index = Vec

function Vec.new(x, y)
    return setmetatable({x = x, y = y}, Vec)
end

function Vec:add(other)
    return Vec.new(self.x + other.x, self.y + other.y)
end

function Vec:dot(other)
    return self.x * other.x + self.y * other.y
end

local function main()
    local acc = Vec.new(0, 0)
    local total = 0
    for i = 0, 300000 - 1 do
        local v = Vec.new(i, i + 1)
        acc = acc:add(v)
        total = total + acc:dot(v) % 1000
    end
    return total, acc.x, acc.y
end
print(string.format("(%d, %d, %d)", main()))
