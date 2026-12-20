--!strict
describe("ShopService", function()
	local env
	local PlayerDataService
	local ShopService
	local ItemCatalog
	local buyRemote

	beforeEach(function()
		env = sandbox.fromDefault()
		ItemCatalog = env:require("ReplicatedStorage.Shared.ItemCatalog")
		PlayerDataService = env:require("ServerScriptService.Server.PlayerDataService")
		ShopService = env:require("ServerScriptService.Server.ShopService")
		PlayerDataService.Start()
		ShopService.Start()
		buyRemote = env:GetRemote("ReplicatedStorage.Remotes.BuyItem")
	end)

	test("handles valid RemoteEvent purchase and notifies client", function()
		local player = env.Players:Add("Knight", 1001)
		buyRemote:FireFromClient(player, "WoodenSword")

		expect(PlayerDataService.HasItem(player, "WoodenSword")).toBe(true)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(100)

		local responses = buyRemote:GetClientCalls(player)
		expect(responses).toHaveLength(1)
		expect(responses[1].args[1]).toBe(true)
		expect(responses[1].args[2]).toBe("Purchased")
	end)

	test("rejects spoofed non-string payloads and insufficient funds", function()
		local player = env.Players:Add("Exploiter", 1002)

		buyRemote:FireFromClient(player, { evil = true })
		buyRemote:FireFromClient(player, "DragonSlayer")

		local responses = buyRemote:GetClientCalls(player)
		expect(responses).toHaveLength(2)
		expect(responses[1].args[1]).toBe(false)
		expect(responses[1].args[2]).toBe("InvalidItem")
		expect(responses[2].args[1]).toBe(false)
		expect(responses[2].args[2]).toBe("InsufficientFunds")
	end)

	test("enforces 2-second purchase cooldown via virtual clock", function()
		local player = env.Players:Add("SpeedBuyer", 1003)
		PlayerDataService.AddCoins(player, 500)

		buyRemote:FireFromClient(player, "WoodenSword")
		buyRemote:FireFromClient(player, "IronBlade")

		local midResponses = buyRemote:GetClientCalls(player)
		expect(midResponses[2].args[2]).toBe("Cooldown")

		env.Clock:Advance(2)
		buyRemote:FireFromClient(player, "IronBlade")

		expect(PlayerDataService.HasItem(player, "IronBlade")).toBe(true)
	end)

	test("applies 20% VIP GamePass discount automatically", function()
		local player = env.Players:Add("VipBuyer", 1004)
		env.MarketplaceService:GrantGamePass(1004, ItemCatalog.VIP_PASS_ID)

		buyRemote:FireFromClient(player, "IronBlade")

		expect(PlayerDataService.HasItem(player, "IronBlade")).toBe(true)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(0)
	end)

	test("grants coin pack through ProcessReceipt", function()
		local player = env.Players:Add("Whale", 1005)
		local decision = env.MarketplaceService:SimulateReceipt({
			PlayerId = 1005,
			ProductId = ItemCatalog.COIN_PACK_PRODUCT_ID,
			PurchaseId = "rcpt-1",
		})

		expect(decision).toBe(Enum.ProductPurchaseDecision.PurchaseGranted)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(700)
	end)
end)
