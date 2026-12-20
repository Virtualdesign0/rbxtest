--!strict
describe("PlayerDataService", function()
	local env
	local PlayerDataService

	beforeEach(function()
		env = sandbox.fromDefault()
		PlayerDataService = env:require("ServerScriptService.Server.PlayerDataService")
		PlayerDataService.Start()
	end)

	test("initializes default profile for new players", function()
		local player = env.Players:Add("Newbie", 101)
		local profile = PlayerDataService.GetProfile(player)

		expect(profile).toBeDefined()
		expect(profile.Coins).toBe(200)
		expect(profile.Inventory).toEqual({})
	end)

	test("loads seeded DataStore profile and saves on PlayerRemoving", function()
		env.DataStore:Seed("PlayerData_v1", "Player_202", {
			Coins = 750,
			Inventory = { "WoodenSword" },
			Equipped = "WoodenSword",
		})

		local player = env.Players:Add("Veteran", 202)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(750)
		expect(PlayerDataService.HasItem(player, "WoodenSword")).toBe(true)

		PlayerDataService.AddCoins(player, 150)
		env.Players:Remove(player)

		local persisted = env.DataStore:Peek("PlayerData_v1", "Player_202")
		expect(persisted.Coins).toBe(900)
		expect(PlayerDataService.GetProfile(player)).toBeNil()
	end)

	test("retries transient DataStore errors using virtual clock backoff", function()
		env.DataStore:Seed("PlayerData_v1", "Player_303", {
			Coins = 500,
			Inventory = {},
			Equipped = nil,
		})
		env.DataStore:SimulateError("PlayerData_v1", "502: Transient failure", 2)

		local player = env.Players:Add("RetryHero", 303)
		expect(PlayerDataService.GetProfile(player)).toBeNil()

		env.Clock:Advance(3)

		expect(player.Kicked).toBe(false)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(500)
		expect(env.DataStore:GetCallCount("PlayerData_v1")).toBe(3)
	end)

	test("kicks player when DataStore fails all retry attempts", function()
		env.DataStore:SimulateError("PlayerData_v1", "502: Outage", 5)

		local player = env.Players:Add("Unlucky", 404)
		env.Clock:Advance(10)

		expect(player.Kicked).toBe(true)
		expect(player.KickReason).toContain("Failed to load")
	end)

	test("flushes all active player profiles on BindToClose", function()
		local p1 = env.Players:Add("Alpha", 501)
		local p2 = env.Players:Add("Beta", 502)
		PlayerDataService.AddCoins(p1, 50)
		PlayerDataService.AddCoins(p2, 300)

		env.game:TriggerBindToClose()

		expect(env.DataStore:Peek("PlayerData_v1", "Player_501").Coins).toBe(250)
		expect(env.DataStore:Peek("PlayerData_v1", "Player_502").Coins).toBe(500)
	end)
end)
