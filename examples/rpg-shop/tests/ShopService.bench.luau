--!strict
local ItemCatalog = require(game:GetService("ReplicatedStorage").Shared.ItemCatalog)

describe("RPG Shop Microbenchmarks", function()
	bench("ItemCatalog.GetEffectivePrice lookup", function()
		local _ = ItemCatalog.GetEffectivePrice("IronBlade", false)
		local _ = ItemCatalog.GetEffectivePrice("DragonSlayer", true)
	end, { timeMs = 100 })

	bench("Sort 200-item player inventory by price", function()
		local items = table.create(200)
		for i = 1, 200 do
			items[i] = { id = "item_" .. i, price = (i * 37) % 1000 }
		end
		table.sort(items, function(a, b)
			return a.price > b.price
		end)
	end, { timeMs = 100 })

	bench("CFrame lookAt + Lerp chain (60 transforms)", function()
		local origin = CFrame.new(0, 5, 0)
		local target = CFrame.lookAt(Vector3.new(20, 5, 30), Vector3.zero)
		local cur = origin
		for i = 1, 60 do
			cur = cur:Lerp(target, i / 60)
		end
	end, { timeMs = 100 })
end)
