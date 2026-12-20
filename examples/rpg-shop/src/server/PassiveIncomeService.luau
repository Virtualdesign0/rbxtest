--!strict
local MemoryStoreService = game:GetService("MemoryStoreService")
local Players = game:GetService("Players")

local PlayerDataService = require(script.Parent.PlayerDataService)

local TICK_SECONDS = 10
local BASE_PAYOUT = 25

local PassiveIncomeService = {}
local boostMap = MemoryStoreService:GetSortedMap("IncomeBoosts")
local runningThread: thread? = nil

function PassiveIncomeService.GrantBoost(player, multiplier: number, durationSeconds: number)
	boostMap:SetAsync(tostring(player.UserId), multiplier, durationSeconds)
end

function PassiveIncomeService.GetMultiplier(player): number
	local mult = boostMap:GetAsync(tostring(player.UserId))
	if type(mult) == "number" and mult > 1 then
		return mult
	end
	return 1
end

function PassiveIncomeService.Start()
	runningThread = task.spawn(function()
		while true do
			task.wait(TICK_SECONDS)
			for _, player in ipairs(Players:GetPlayers()) do
				if PlayerDataService.GetProfile(player) then
					local mult = PassiveIncomeService.GetMultiplier(player)
					PlayerDataService.AddCoins(player, BASE_PAYOUT * mult)
				end
			end
		end
	end)
end

function PassiveIncomeService.Stop()
	if runningThread then
		task.cancel(runningThread)
		runningThread = nil
	end
end

return PassiveIncomeService
