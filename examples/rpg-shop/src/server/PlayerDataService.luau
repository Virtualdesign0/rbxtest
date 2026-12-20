--!strict
local DataStoreService = game:GetService("DataStoreService")
local Players = game:GetService("Players")

local STORE_NAME = "PlayerData_v1"
local MAX_RETRIES = 3
local RETRY_DELAY = 1

local PlayerDataService = {}
local profiles: { [number]: { Coins: number, Inventory: { string }, Equipped: string? } } = {}
local store = DataStoreService:GetDataStore(STORE_NAME)

local function defaultProfile()
	return {
		Coins = 200,
		Inventory = {},
		Equipped = nil,
	}
end

local function loadWithRetry(key: string)
	for attempt = 1, MAX_RETRIES do
		local ok, result = pcall(function()
			return store:GetAsync(key)
		end)
		if ok then
			return true, result
		end
		if attempt < MAX_RETRIES then
			task.wait(RETRY_DELAY * attempt)
		end
	end
	return false, nil
end

function PlayerDataService.LoadPlayer(player)
	local key = "Player_" .. tostring(player.UserId)
	local ok, saved = loadWithRetry(key)
	if not ok then
		player:Kick("Failed to load your save data. Please rejoin.")
		return nil
	end
	local profile = if type(saved) == "table" then saved else defaultProfile()
	profiles[player.UserId] = profile
	return profile
end

function PlayerDataService.SavePlayer(player): boolean
	local profile = profiles[player.UserId]
	if not profile then
		return false
	end
	local key = "Player_" .. tostring(player.UserId)
	local ok = pcall(function()
		store:SetAsync(key, profile)
	end)
	return ok
end

function PlayerDataService.GetProfile(player)
	return profiles[player.UserId]
end

function PlayerDataService.AddCoins(player, amount: number): number
	local profile = profiles[player.UserId]
	assert(profile ~= nil, "Profile not loaded")
	assert(type(amount) == "number" and amount > 0 and amount == amount, "Invalid coin amount")
	profile.Coins += amount
	return profile.Coins
end

function PlayerDataService.SpendCoins(player, amount: number): boolean
	local profile = profiles[player.UserId]
	if not profile or type(amount) ~= "number" or amount <= 0 or amount ~= amount then
		return false
	end
	if profile.Coins < amount then
		return false
	end
	profile.Coins -= amount
	return true
end

function PlayerDataService.HasItem(player, itemId: string): boolean
	local profile = profiles[player.UserId]
	if not profile then
		return false
	end
	for i = 1, #profile.Inventory do
		if profile.Inventory[i] == itemId then
			return true
		end
	end
	return false
end

function PlayerDataService.GrantItem(player, itemId: string): boolean
	local profile = profiles[player.UserId]
	if not profile or PlayerDataService.HasItem(player, itemId) then
		return false
	end
	table.insert(profile.Inventory, itemId)
	return true
end

function PlayerDataService.Start()
	Players.PlayerAdded:Connect(function(player)
		PlayerDataService.LoadPlayer(player)
	end)

	Players.PlayerRemoving:Connect(function(player)
		PlayerDataService.SavePlayer(player)
		profiles[player.UserId] = nil
	end)

	game:BindToClose(function()
		for _, player in ipairs(Players:GetPlayers()) do
			PlayerDataService.SavePlayer(player)
		end
	end)
end

return PlayerDataService
