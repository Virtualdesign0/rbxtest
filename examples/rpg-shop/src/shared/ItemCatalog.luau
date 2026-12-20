--!strict
local ItemCatalog = {}

ItemCatalog.VIP_PASS_ID = 9001
ItemCatalog.VIP_DISCOUNT = 0.2
ItemCatalog.COIN_PACK_PRODUCT_ID = 5001
ItemCatalog.COIN_PACK_AMOUNT = 500

ItemCatalog.Items = {
	WoodenSword = {
		Id = "WoodenSword",
		Name = "Wooden Sword",
		Price = 100,
		Damage = 12,
		Rarity = "Common",
	},
	IronBlade = {
		Id = "IronBlade",
		Name = "Iron Blade",
		Price = 250,
		Damage = 28,
		Rarity = "Rare",
	},
	DragonSlayer = {
		Id = "DragonSlayer",
		Name = "Dragon Slayer",
		Price = 1000,
		Damage = 95,
		Rarity = "Legendary",
	},
}

function ItemCatalog.Get(itemId: string)
	if type(itemId) ~= "string" then
		return nil
	end
	return ItemCatalog.Items[itemId]
end

function ItemCatalog.GetEffectivePrice(itemId: string, isVip: boolean): number?
	local item = ItemCatalog.Get(itemId)
	if not item then
		return nil
	end
	if isVip then
		return math.floor(item.Price * (1 - ItemCatalog.VIP_DISCOUNT))
	end
	return item.Price
end

return ItemCatalog
