-- What Roblox does by itself while a game runs: characters, tweens, teams and players that leave.
local Players: any = game:GetService("Players")
local TweenService = game:GetService("TweenService")

describe("humanoids", function()
	local function newCharacter()
		local character = Instance.new("Model")
		local root = Instance.new("Part")
		root.Name = "HumanoidRootPart"
		root.Parent = character
		character.PrimaryPart = root
		local humanoid = Instance.new("Humanoid")
		humanoid.Parent = character
		character.Parent = workspace
		return character, humanoid, root
	end

	test("die once, whichever way the health is lost", function()
		local _, humanoid = newCharacter()
		local died, changed = mock.fn(), mock.fn()
		humanoid.Died:Connect(died)
		humanoid.HealthChanged:Connect(changed)
		humanoid.Health = 250
		expect(humanoid.Health).toBe(100)
		humanoid:TakeDamage(30)
		expect(changed).toHaveBeenLastCalledWith(70)
		humanoid.Health = -5
		expect(humanoid.Health).toBe(0)
		expect(humanoid:GetState()).toBe(Enum.HumanoidStateType.Dead)
		humanoid.Health = 100
		expect(humanoid.Health).toBe(0)
		expect(died).toHaveBeenCalledTimes(1)
		expect(changed).toHaveBeenCalledTimes(2)
	end)

	test("a force field stops TakeDamage, but not a new health", function()
		local character, humanoid = newCharacter()
		Instance.new("ForceField", character)
		humanoid:TakeDamage(30)
		expect(humanoid.Health).toBe(100)
		humanoid.Health = 50
		expect(humanoid.Health).toBe(50)
	end)

	test("walk to a point, for 8 seconds at most", function()
		local _, humanoid, root = newCharacter()
		humanoid.WalkSpeed = 10
		humanoid:MoveTo(Vector3.new(20, 0, 0))
		local start = os.clock()
		expect(humanoid.MoveToFinished:Wait()).toBe(true)
		expect(os.clock() - start).toBeCloseTo(2, 1)
		expect(root.Position).toBe(Vector3.new(20, 0, 0))
		humanoid:MoveTo(Vector3.new(500, 0, 0))
		expect(humanoid.MoveToFinished:Wait()).toBe(false)
		expect(root.Position.X).toBeCloseTo(100)
	end)

	test("play animations", function()
		local _, humanoid = newCharacter()
		local animation = Instance.new("Animation")
		local animator: any = Instance.new("Animator", humanoid)
		local track = animator:LoadAnimation(animation)
		track.Looped = true
		track:Play()
		expect(track.IsPlaying).toBe(true)
		expect(animator:GetPlayingAnimationTracks()).toEqual({ track })
		track:Stop()
		expect(track.IsPlaying).toBe(false)
		track.Looped = false
		track:Play()
		track.Ended:Wait()
		expect(animator:GetPlayingAnimationTracks()).toEqual({})
	end)
end)

describe("tweens", function()
	local function newPart()
		local part = Instance.new("Part")
		part.Position = Vector3.zero
		return part
	end
	local linear = TweenInfo.new(1, Enum.EasingStyle.Linear)

	test("pass through the values in between", function()
		local part = newPart()
		local tween = TweenService:Create(part, linear, { Position = Vector3.new(10, 0, 0), Transparency = 1 })
		tween:Play()
		expect(tween.PlaybackState).toBe(Enum.PlaybackState.Playing)
		task.wait(0.5)
		expect(part.Position.X).toBeCloseTo(5, 0)
		expect(part.Transparency).toBeCloseTo(0.5, 1)
		expect(tween.Completed:Wait()).toBe(Enum.PlaybackState.Completed)
		expect(part.Position).toBe(Vector3.new(10, 0, 0))
		expect(typeof(tween)).toBe("Instance")
	end)

	test("can pause, go on and be cancelled", function()
		local part = newPart()
		local tween = TweenService:Create(part, linear, { Transparency = 1 })
		local completed = mock.fn()
		tween.Completed:Connect(completed)
		tween:Play()
		task.wait(0.25)
		tween:Pause()
		local paused = part.Transparency
		task.wait(5)
		expect(part.Transparency).toBe(paused)
		expect(completed).never.toHaveBeenCalled()
		tween:Play()
		task.wait(0.25)
		expect(part.Transparency).toBeCloseTo(0.5, 1)
		tween:Cancel()
		expect(completed).toHaveBeenCalledWith(Enum.PlaybackState.Cancelled)
	end)

	test("a newer tween takes a property over", function()
		local part = newPart()
		local first = TweenService:Create(part, linear, { Transparency = 1 })
		local second = TweenService:Create(part, linear, { Transparency = 0.5 })
		first:Play()
		task.wait(0.1)
		second:Play()
		expect(first.PlaybackState).toBe(Enum.PlaybackState.Cancelled)
		task.wait(2)
		expect(part.Transparency).toBe(0.5)
	end)

	test("wait, repeat and reverse", function()
		local part = newPart()
		local info = TweenInfo.new(1, Enum.EasingStyle.Linear, Enum.EasingDirection.Out, 1, true, 2)
		local tween = TweenService:Create(part, info, { Transparency = 1 })
		local start = os.clock()
		tween:Play()
		expect(tween.PlaybackState).toBe(Enum.PlaybackState.Delayed)
		tween.Completed:Wait()
		expect(os.clock() - start).toBeCloseTo(6, 1)
		expect(part.Transparency).toBe(0)
	end)

	test("name the property that does not exist", function()
		expect(function()
			TweenService:Create(newPart(), linear, { Sise = 1 })
		end).toThrow("no property named 'Sise' for object 'Part'")
	end)

	test("every easing style starts at 0 and ends at 1", function()
		expect(function()
			TweenInfo.new(1, Enum.EasingStyle.Spring)
		end).toThrow("TweenInfo.new does not support Enum.EasingStyle.Spring")
		for _, style in Enum.EasingStyle:GetEnumItems() do
			if style == Enum.EasingStyle.Bezier or style == Enum.EasingStyle.Spring then
				continue
			end
			for _, direction in Enum.EasingDirection:GetEnumItems() do
				expect(TweenService:GetValue(0, style, direction)).toBeCloseTo(0, 2)
				expect(TweenService:GetValue(1, style, direction)).toBeCloseTo(1, 2)
			end
		end
		expect(TweenService:GetValue(0.5, Enum.EasingStyle.Quad, Enum.EasingDirection.Out)).toBe(0.75)
	end)
end)

describe("players", function()
	test("the character goes when its player leaves", function()
		local player = Players:Add("Ada", 7)
		local character = player:SpawnCharacter()
		local seen = {}
		Players.PlayerRemoving:Connect(function(leaving, reason)
			table.insert(seen, { "leaving", leaving.Name, reason, leaving.Parent == Players })
		end)
		player.CharacterRemoving:Connect(function()
			table.insert(seen, { "character" })
		end)
		player:Kick("bye")
		expect(seen).toEqual({
			{ "leaving", "Ada", Enum.PlayerExitReason.CreatorKick, true } :: { any },
			{ "character" },
		})
		expect(character.Parent).toBeNil()
		expect(Players:GetPlayers()).toEqual({})
	end)

	test("a character starts with the tools of StarterPack", function()
		local sword = Instance.new("Tool", game:GetService("StarterPack"))
		sword.Name = "Sword"
		local player = Players:Add("Bob")
		player:LoadCharacter()
		player:LoadCharacter()
		expect(#player.Backpack:GetChildren()).toBe(1)
		expect(player.Backpack.Sword).never.toBe(sword)
		player:Kick()
	end)

	test("teams know their players", function()
		local Teams = game:GetService("Teams")
		local red = Instance.new("Team")
		red.Name, red.TeamColor = "Red", BrickColor.new("Bright red")
		red.Parent = Teams
		local joined = mock.fn()
		red.PlayerAdded:Connect(joined)
		local player = Players:Add("Cem")
		player.Team = red
		expect(Teams:GetTeams()).toEqual({ red })
		expect(red:GetPlayers()).toEqual({ player })
		expect(player.TeamColor).toBe(red.TeamColor)
		expect(joined).toHaveBeenCalledWith(player)
		player:Kick()
		expect(red:GetPlayers()).toEqual({})
	end)

	test("bans are kept, and send the player away", function()
		Players:Add("Eve", 66)
		Players:BanAsync({ UserIds = { 66 }, Duration = 60, DisplayReason = "Cheating" })
		expect(Players:GetPlayerByUserId(66)).toBeNil()
		Players:UnbanAsync({ UserIds = { 66 } })
		local history = Players:GetBanHistoryAsync(66):GetCurrentPage()
		expect(history[1].Ban).toBe(false)
		expect(history[2]).toMatchObject({ Ban = true, Duration = 60, DisplayReason = "Cheating" })
	end)
end)

describe("models", function()
	test("move as one", function()
		local model = Instance.new("Model")
		local part = Instance.new("Part")
		part.Position = Vector3.zero
		part.Parent = model
		expect(function()
			model:SetPrimaryPartCFrame(CFrame.identity)
		end).toThrow("no PrimaryPart has been set")
		model.PrimaryPart = part
		model:SetPrimaryPartCFrame(CFrame.new(1, 2, 3))
		expect(model:GetPrimaryPartCFrame()).toBe(CFrame.new(1, 2, 3))
		model:TranslateBy(Vector3.new(0, 1, 0))
		expect(part.Position).toBe(Vector3.new(1, 3, 3))
		model:MoveTo(Vector3.new(9, 9, 9))
		expect(part.Position).toBe(Vector3.new(9, 9, 9))
	end)
end)

describe("services", function()
	test("a data store is listed once it holds something", function()
		local DataStoreService = game:GetService("DataStoreService")
		DataStoreService:GetDataStore("Empty")
		DataStoreService:GetDataStore("Coins"):SetAsync("a", 1)
		DataStoreService:GetDataStore("Coins", "other"):SetAsync("a", 1)
		local names = {}
		for _, info in DataStoreService:ListDataStoresAsync():GetCurrentPage() do
			table.insert(names, info.DataStoreName)
		end
		expect(names).toEqual({ "Coins" })
	end)

	test("products have to be described first", function()
		local MarketplaceService: any = game:GetService("MarketplaceService")
		expect(function()
			MarketplaceService:GetProductInfo(5)
		end).toThrow("rbxtest does not know product 5")
		MarketplaceService:SetProductInfo(5, { Name = "Sword", PriceInRobux = 25 })
		expect(MarketplaceService:GetProductInfoAsync(5).PriceInRobux).toBe(25)
	end)

	test("actors get messages", function()
		local actor: any = Instance.new("Actor")
		local got = mock.fn()
		actor:BindToMessage("Hit", got)
		actor:SendMessage("Hit", 5)
		task.wait()
		expect(got).toHaveBeenCalledWith(5)
	end)
end)
