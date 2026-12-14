-- Globals on purpose, like the Python version's module-level loop.
total = 0
for i = 0, 3000000 - 1 do
    total = total + i % 7
end
print(total)
