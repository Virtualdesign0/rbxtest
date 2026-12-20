--!strict
local MarketplaceService = game:GetService("MarketplaceService")
local Players = game:GetService("Players")
local ReplicatedStorage = game:GetService("ReplicatedStorage")

local ItemCatalog = require(ReplicatedStorage.Shared.ItemCatalog)
local PlayerDataService = require(script.Parent.PlayerDataService)

local COOLDOWN_SECONDS = 2

local ShopService = {}
local lastPurchaseAt: { [number]: number } = {}

function ShopService.PurchaseItem(player, itemId: any): (boolean, string)
	if type(itemId) ~= "string" then
		return false, "InvalidItem"
	end

	local now = os.clock()
	local prev = lastPurchaseAt[player.UserId]
	if prev ~= nil and (now - prev) < COOLDOWN_SECONDS then
		return false, "Cooldown"
	end

	local item = ItemCatalog.Get(itemId)
	if not item then
		return false, "UnknownItem"
	end

	if PlayerDataService.HasItem(player, itemId) then
		return false, "AlreadyOwned"
	end

	local isVip = MarketplaceService:UserOwnsGamePassAsync(player.UserId, ItemCatalog.VIP_PASS_ID)
	local price = ItemCatalog.GetEffectivePrice(itemId, isVip)
	if not price then
		return false, "UnknownItem"
	end

	if not PlayerDataService.SpendCoins(player, price) then
		return false, "InsufficientFunds"
	end

	PlayerDataService.GrantItem(player, itemId)
	lastPurchaseAt[player.UserId] = now
	return true, "Purchased"
end

function ShopService.Start()
	local remotes = ReplicatedStorage:FindFirstChild("Remotes")
	local buyRemote = remotes:FindFirstChild("BuyItem")

	buyRemote.OnServerEvent:Connect(function(player, itemId)
		local ok, reason = ShopService.PurchaseItem(player, itemId)
		buyRemote:FireClient(player, ok, reason, itemId)
	end)

	MarketplaceService.ProcessReceipt = function(receiptInfo)
		local player = Players:GetPlayerByUserId(receiptInfo.PlayerId)
		if not player or not PlayerDataService.GetProfile(player) then
			return Enum.ProductPurchaseDecision.NotProcessedYet
		end
		if receiptInfo.ProductId == ItemCatalog.COIN_PACK_PRODUCT_ID then
			PlayerDataService.AddCoins(player, ItemCatalog.COIN_PACK_AMOUNT)
			return Enum.ProductPurchaseDecision.PurchaseGranted
		end
		return Enum.ProductPurchaseDecision.NotProcessedYet
	end
end

return ShopService
