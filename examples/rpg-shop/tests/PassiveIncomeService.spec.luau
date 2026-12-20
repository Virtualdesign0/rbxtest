--!strict
describe("PassiveIncomeService", function()
	local env
	local PlayerDataService
	local PassiveIncomeService

	beforeEach(function()
		env = sandbox.fromDefault()
		PlayerDataService = env:require("ServerScriptService.Server.PlayerDataService")
		PassiveIncomeService = env:require("ServerScriptService.Server.PassiveIncomeService")
		PlayerDataService.Start()
		PassiveIncomeService.Start()
	end)

	afterEach(function()
		PassiveIncomeService.Stop()
	end)

	test("pays 25 coins every 10 seconds across a full simulated minute", function()
		local player = env.Players:Add("Farmer", 2001)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(200)

		env.Clock:Advance(60)

		expect(PlayerDataService.GetProfile(player).Coins).toBe(350)
	end)

	test("doubles payout while MemoryStore TTL boost is active and expires cleanly", function()
		local player = env.Players:Add("Boosted", 2002)
		PassiveIncomeService.GrantBoost(player, 2, 25)

		env.Clock:Advance(20)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(300)

		env.Clock:Advance(10)
		expect(PlayerDataService.GetProfile(player).Coins).toBe(325)
	end)
end)
