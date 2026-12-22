return function(InstanceModule, Signal, DataTypes, scheduler, host, Cloud)
	local function deepClone(val, seen)
		if type(val) ~= "table" then
			return val
		end
		if getmetatable(val) ~= nil then
			return val
		end
		seen = seen or {}
		if seen[val] then
			return seen[val]
		end
		local copy = {}
		seen[val] = copy
		for k, v in pairs(val) do
			copy[deepClone(k, seen)] = deepClone(v, seen)
		end
		return copy
	end

	local function createDataModel(virtualTree)
		local gameInst = InstanceModule.new("DataModel")
		rawget(gameInst, "_state").name = "Game"
		local services = {}
		local closeCallbacks = {}
		local runContext = "server"

		local function registerService(className, displayName)
			local svc = InstanceModule.new(className)
			rawget(svc, "_state").name = displayName or className
			svc.Parent = gameInst
			services[className] = svc
			return svc
		end

		local collectionService = registerService("CollectionService")
		do
			local tagSets = {}
			local addedSignals = {}
			local removedSignals = {}
			local extras = rawget(collectionService, "_state").extras

			extras.AddTag = function(_, inst, tag)
				local instTags = rawget(inst, "_state").tags
				if instTags[tag] then
					return
				end
				instTags[tag] = true
				-- An instance outside the game has the tag, but the service does not list it yet.
				if not InstanceModule.isInDataModel(inst) then
					return
				end
				tagSets[tag] = tagSets[tag] or {}
				tagSets[tag][inst] = true
				if addedSignals[tag] then
					addedSignals[tag]:Fire(inst)
				end
			end

			extras.RemoveTag = function(_, inst, tag)
				local instTags = rawget(inst, "_state").tags
				if not instTags[tag] then
					return
				end
				instTags[tag] = nil
				local wasListed = tagSets[tag] ~= nil and tagSets[tag][inst] ~= nil
				if tagSets[tag] then
					tagSets[tag][inst] = nil
				end
				if wasListed and removedSignals[tag] then
					removedSignals[tag]:Fire(inst)
				end
			end

			extras.HasTag = function(_, inst, tag)
				return rawget(inst, "_state").tags[tag] == true
			end

			extras.GetAllTags = function()
				local all = {}
				for tag, instances in tagSets do
					if next(instances) ~= nil then
						table.insert(all, tag)
					end
				end
				table.sort(all)
				return all
			end
			extras.GetTags = function(_, inst)
				return inst:GetTags()
			end

			extras.GetTagged = function(_, tag)
				local out = {}
				if tagSets[tag] then
					for inst in pairs(tagSets[tag]) do
						table.insert(out, inst)
					end
				end
				return out
			end

			extras.GetInstanceAddedSignal = function(_, tag)
				if not addedSignals[tag] then
					addedSignals[tag] = Signal.new()
				end
				return addedSignals[tag]
			end

			extras.GetInstanceRemovedSignal = function(_, tag)
				if not removedSignals[tag] then
					removedSignals[tag] = Signal.new()
				end
				return removedSignals[tag]
			end

			extras._OnWorldPresenceChanged = function(_, inst, entered)
				local instTags = rawget(inst, "_state").tags
				for tag in pairs(instTags) do
					if entered then
						tagSets[tag] = tagSets[tag] or {}
						tagSets[tag][inst] = true
						if addedSignals[tag] then
							addedSignals[tag]:Fire(inst)
						end
					else
						if tagSets[tag] then
							tagSets[tag][inst] = nil
						end
						if removedSignals[tag] then
							removedSignals[tag]:Fire(inst)
						end
					end
				end
			end

			InstanceModule.setCollectionHook(collectionService)
		end

		local workspaceInst = registerService("Workspace")
		do
			local st = rawget(workspaceInst, "_state")
			st.props.Gravity = 196.2
			st.props.StreamingEnabled = false
			st.props.DistributedGameTime = 0

			local camera = InstanceModule.new("Camera")
			camera.Name = "Camera"
			camera.CFrame = DataTypes.CFrame.identity
			camera.ViewportSize = DataTypes.Vector2.new(1920, 1080)
			camera.FieldOfView = 70
			rawget(camera, "_state").extras.WorldToViewportPoint = function(_, pos)
				return DataTypes.Vector3.new(pos.X, pos.Y, pos.Z), true
			end
			camera.Parent = workspaceInst
			st.props.CurrentCamera = camera

			local terrain = InstanceModule.new("Terrain")
			terrain.Name = "Terrain"
			terrain.Parent = workspaceInst
			st.props.Terrain = terrain

			local raycastHandler = nil
			local serverTimeTick = 0
			st.extras.GetServerTimeNow = function()
				serverTimeTick += 1e-6
				return 1700000000 + scheduler.now() + serverTimeTick
			end
			st.extras.MockRaycast = function(_, fn)
				raycastHandler = fn
			end
			st.extras.Raycast = function(_, origin, direction, params)
				if raycastHandler then
					return raycastHandler(origin, direction, params)
				end
				return nil
			end
			st.extras.Blockcast = function()
				return nil
			end
			st.extras.Spherecast = function()
				return nil
			end
			st.extras.GetPartsInPart = function()
				return {}
			end
			st.extras.GetPartBoundsInRadius = function()
				return {}
			end
			st.extras.GetPartBoundsInBox = function()
				return {}
			end
			st.extras.BulkMoveTo = function(_, parts, cframes)
				for i = 1, math.min(#parts, #cframes) do
					parts[i].CFrame = cframes[i]
				end
			end
		end
		local replicatedStorage = registerService("ReplicatedStorage")
		local serverStorage = registerService("ServerStorage")
		local serverScriptService = registerService("ServerScriptService")
		registerService("ReplicatedFirst")
		registerService("StarterGui")
		registerService("StarterPack")
		local starterPlayer = registerService("StarterPlayer")
		do
			local sp = rawget(starterPlayer, "_state").props
			sp.CharacterWalkSpeed = 16
			sp.CharacterJumpPower = 50
			sp.CharacterJumpHeight = 7.2
			sp.CharacterUseJumpPower = true
			sp.CharacterMaxSlopeAngle = 89
			sp.AutoJumpEnabled = true
			sp.LoadCharacterAppearance = true
			sp.CameraMaxZoomDistance = 128
			sp.CameraMinZoomDistance = 0.5
		end
		local lightingService = registerService("Lighting")
		do
			local lp = rawget(lightingService, "_state").props
			lp.ClockTime = 14
			lp.TimeOfDay = "14:00:00"
			lp.Brightness = 2
			lp.Ambient = DataTypes.Color3.new(0, 0, 0)
			lp.OutdoorAmbient = DataTypes.Color3.fromRGB(128, 128, 128)
			lp.GlobalShadows = true
			lp.FogStart = 0
			lp.FogEnd = 100000
			lp.ExposureCompensation = 0
		end
		registerService("SoundService")
		registerService("LocalizationService")
		registerService("TestService")

		local playersService = registerService("Players")
		do
			local playerList = {}
			local nextUserId = 1000
			local playerAdded = Signal.new()
			local playerRemoving = Signal.new()
			local playerMembershipChanged = Signal.new()
			local extras = rawget(playersService, "_state").extras

			extras.PlayerAdded = playerAdded
			extras.PlayerRemoving = playerRemoving
			extras.PlayerMembershipChanged = playerMembershipChanged
			extras.LocalPlayer = nil

			extras.GetPlayers = function()
				return table.clone(playerList)
			end

			extras.GetPlayerByUserId = function(_, userId)
				for i = 1, #playerList do
					if playerList[i].UserId == userId then
						return playerList[i]
					end
				end
				return nil
			end

			extras.GetPlayerFromCharacter = function(_, character)
				if character == nil then
					return nil
				end
				for i = 1, #playerList do
					if playerList[i].Character == character then
						return playerList[i]
					end
				end
				return nil
			end

			-- A new character gets fresh copies of the tools it starts with.
			local function fillBackpack(player)
				local backpack = player:FindFirstChildOfClass("Backpack")
				if backpack == nil then
					return
				end
				backpack:ClearAllChildren()
				local sources = { gameInst:FindFirstChildOfClass("StarterPack"), player:FindFirstChildOfClass("StarterGear") }
				for _, source in sources do
					for _, item in source:GetChildren() do
						local copy = item:Clone()
						if copy then
							copy.Parent = backpack
						end
					end
				end
			end

			extras.Add = function(_, name, userId, opts)
				opts = opts or {}
				if userId == nil then
					nextUserId += 1
					userId = nextUserId
				end
				local player = InstanceModule.new("Player")
				local st = rawget(player, "_state")
				st.name = name or ("Player" .. tostring(userId))
				st.props.DisplayName = opts.DisplayName or st.name
				st.props.UserId = userId
				st.props.AccountAge = opts.AccountAge or 365
				st.props.MembershipType = opts.MembershipType or DataTypes.Enum.MembershipType.None
				if opts.Team then
					player.Team = opts.Team
				end
				st.props.Character = opts.Character
				st.props.Kicked = false
				st.props.KickReason = nil

				local groupRanks = opts.GroupRanks or {}
				local charAdded = Signal.new()
				local charRemoving = Signal.new()
				local charAppearanceLoaded = Signal.new()
				local idled = Signal.new()
				local chatted = Signal.new()

				st.extras.CharacterAdded = charAdded
				st.extras.CharacterRemoving = charRemoving
				st.extras.CharacterAppearanceLoaded = charAppearanceLoaded
				st.extras.Idled = idled
				st.extras.Chatted = chatted
				st.extras.Kick = function(self, reason)
					rawget(self, "_state").props.Kicked = true
					rawget(self, "_state").props.KickReason = reason or ""
					extras.Remove(nil, self, "CreatorKick")
				end
				st.extras.IsInGroup = function(_, groupId)
					return (groupRanks[groupId] or 0) > 0
				end
				st.extras.GetRankInGroup = function(_, groupId)
					return groupRanks[groupId] or 0
				end
				st.extras.SetGroupRank = function(_, groupId, rank)
					groupRanks[groupId] = rank
				end
				st.extras.SpawnCharacter = function(self)
					local prevChar = rawget(self, "_state").props.Character
					if prevChar ~= nil then
						charRemoving:Fire(prevChar)
						self.Character = nil
						pcall(function()
							prevChar:Destroy()
						end)
					end
					local char = InstanceModule.new("Model")
					char.Name = self.Name
					local hrp = InstanceModule.new("Part", char)
					hrp.Name = "HumanoidRootPart"
					hrp:SetNetworkOwner(self)
					local lowerTorso = InstanceModule.new("Part", char)
					lowerTorso.Name = "LowerTorso"
					local upperTorso = InstanceModule.new("Part", char)
					upperTorso.Name = "UpperTorso"
					local head = InstanceModule.new("Part", char)
					head.Name = "Head"
					local leftArm = InstanceModule.new("Part", char)
					leftArm.Name = "LeftUpperArm"
					local rightArm = InstanceModule.new("Part", char)
					rightArm.Name = "RightUpperArm"
					local leftLeg = InstanceModule.new("Part", char)
					leftLeg.Name = "LeftUpperLeg"
					local rightLeg = InstanceModule.new("Part", char)
					rightLeg.Name = "RightUpperLeg"

					local function attachJoint(name, parentPart, p0, p1)
						local j = InstanceModule.new("Motor6D", parentPart)
						j.Name = name
						j.Part0 = p0
						j.Part1 = p1
					end
					attachJoint("Root", lowerTorso, hrp, lowerTorso)
					attachJoint("Waist", upperTorso, lowerTorso, upperTorso)
					attachJoint("Neck", head, upperTorso, head)
					attachJoint("LeftShoulder", leftArm, upperTorso, leftArm)
					attachJoint("RightShoulder", rightArm, upperTorso, rightArm)
					attachJoint("LeftHip", leftLeg, lowerTorso, leftLeg)
					attachJoint("RightHip", rightLeg, lowerTorso, rightLeg)

					local hum = InstanceModule.new("Humanoid", char)
					hum.RigType = DataTypes.Enum.HumanoidRigType.R15
					char.PrimaryPart = hrp
					char.Parent = workspaceInst
					self.Character = char
					fillBackpack(self)
					charAdded:Fire(char)
					charAppearanceLoaded:Fire(char)
					return char
				end
				st.extras.LoadCharacter = function(self)
					return self:SpawnCharacter()
				end
				st.extras.LoadCharacterAsync = function(self)
					return self:SpawnCharacter()
				end

				table.insert(playerList, player)
				player.Parent = playersService
				local playerGui = InstanceModule.new("PlayerGui")
				playerGui.Name = "PlayerGui"
				playerGui.Parent = player
				local playerScripts = InstanceModule.new("PlayerScripts")
				playerScripts.Name = "PlayerScripts"
				playerScripts.Parent = player
				local backpack = InstanceModule.new("Backpack")
				backpack.Name = "Backpack"
				backpack.Parent = player
				local starterGear = InstanceModule.new("StarterGear")
				starterGear.Name = "StarterGear"
				starterGear.Parent = player
				playerAdded:Fire(player)
				return player
			end

			local leaving = {}
			extras.Remove = function(_, player, exitReason)
				local index = table.find(playerList, player)
				if index == nil or leaving[player] then
					return
				end
				leaving[player] = true
				playerRemoving:Fire(player, DataTypes.Enum.PlayerExitReason[exitReason or "Unknown"])
				table.remove(playerList, table.find(playerList, player))
				leaving[player] = nil
				local character = player.Character
				if DataTypes.typeof(character) == "Instance" then
					player.CharacterRemoving:Fire(character)
					character:Destroy()
				end
				player.Parent = nil
			end

			local banHistory = {}
			extras.BanAsync = function(_, config)
				if type(config.UserIds) ~= "table" or type(config.Duration) ~= "number" then
					error("Players:BanAsync() needs UserIds and Duration", 0)
				elseif config.Duration ~= -1 and config.Duration <= 0 then
					error("Players:BanAsync() needs a Duration above 0, or -1 for ever", 0)
				end
				for _, userId in config.UserIds do
					banHistory[userId] = banHistory[userId] or {}
					table.insert(banHistory[userId], 1, {
						Ban = true,
						Duration = config.Duration,
						DisplayReason = config.DisplayReason or "",
						PrivateReason = config.PrivateReason or "",
						StartTime = DataTypes.DateTime.now():ToIsoDate(),
						PlaceId = if config.ApplyToUniverse == false then gameInst.PlaceId else -1,
					})
					local player = extras.GetPlayerByUserId(nil, userId)
					if player then
						player:Kick(config.DisplayReason)
					end
				end
			end
			extras.UnbanAsync = function(_, config)
				for _, userId in config.UserIds do
					banHistory[userId] = banHistory[userId] or {}
					table.insert(banHistory[userId], 1, {
						Ban = false,
						Duration = 0,
						DisplayReason = "",
						PrivateReason = "",
						StartTime = DataTypes.DateTime.now():ToIsoDate(),
						PlaceId = -1,
					})
				end
			end
			extras.GetBanHistoryAsync = function(_, userId)
				return {
					IsFinished = true,
					GetCurrentPage = function()
						return deepClone(banHistory[userId] or {})
					end,
					AdvanceToNextPageAsync = function()
						error("No pages to advance to", 0)
					end,
				}
			end
			extras.GetUserThumbnailAsync = function(_, userId)
				return string.format("rbxthumb://type=AvatarHeadShot&id=%s&w=150&h=150", tostring(userId)), true
			end

			extras.SetLocalPlayer = function(_, player)
				extras.LocalPlayer = player
			end

			local registeredUsers = { [1] = "Roblox" }
			local registeredByName = { Roblox = 1 }

			extras.RegisterUser = function(_, userId, username)
				registeredUsers[userId] = username
				registeredByName[username] = userId
			end

			extras.GetNameFromUserIdAsync = function(_, userId)
				local existing = extras.GetPlayerByUserId(playersService, userId)
				if existing then
					return existing.Name
				end
				if registeredUsers[userId] then
					return registeredUsers[userId]
				end
				return "Player" .. tostring(userId)
			end

			extras.GetUserIdFromNameAsync = function(_, name)
				for i = 1, #playerList do
					if playerList[i].Name == name then
						return playerList[i].UserId
					end
				end
				if registeredByName[name] then
					return registeredByName[name]
				end
				error("Players:GetUserIdFromNameAsync() failed: Unknown user " .. tostring(name), 2)
			end

			InstanceModule.setPlayerFinder(function(character)
				return extras.GetPlayerFromCharacter(playersService, character)
			end)
			InstanceModule.setLocalPlayerFinder(function()
				return extras.LocalPlayer
			end)

			extras.GetFriendsAsync = function()
				return {
					IsFinished = true,
					GetCurrentPage = function()
						return {}
					end,
					AdvanceToNextPageAsync = function() end,
				}
			end
		end

		local dataStoreService = registerService("DataStoreService")
		local memoryStoreService = registerService("MemoryStoreService")
		do
			-- Both services use the same cloud as chaos tests, but here it answers at once.
			local simulatedErrors = {}
			local simulatedLatency = 0
			local requestBudget = 100
			local callCounts = {}
			local totalCalls = 0
			local memoryOutage = nil
			local memoryLatency = 0

			local function storeId(name, scope)
				return (scope or "global") .. "::" .. name
			end

			local function waitFor(seconds)
				if seconds > 0 and coroutine.running() ~= nil then
					scheduler.wait(seconds)
				end
			end

			local function beforeMemoryRequest()
				waitFor(memoryLatency)
				local outage = memoryOutage
				if outage then
					outage.remaining -= 1
					if outage.remaining <= 0 then
						memoryOutage = nil
					end
					error(outage.message, 0)
				end
			end

			local function beforeStoreRequest(store)
				local id = storeId(store.name, store.scope)
				totalCalls += 1
				callCounts[id] = (callCounts[id] or 0) + 1
				waitFor(simulatedLatency)
				local key = if simulatedErrors[id] then id else "*"
				local failure = simulatedErrors[key]
				if failure then
					failure.remaining -= 1
					if failure.remaining <= 0 then
						simulatedErrors[key] = nil
					end
					error(failure.message, 0)
				end
			end

			local cloud = Cloud.new({
				scheduler = scheduler,
				direct = function(_, store)
					if store then
						beforeStoreRequest(store)
					else
						beforeMemoryRequest()
					end
				end,
			})
			cloud.connect({
				name = "server",
				owner = {},
				scheduler = scheduler,
				queues = {},
				seen = {},
				keyArrival = {},
			}, { DataStore = dataStoreService, MemoryStore = memoryStoreService })

			local extras = rawget(dataStoreService, "_state").extras
			extras.Peek = function(_, name, key, scope)
				return cloud.saved(name, key, scope)
			end
			extras.Seed = function(_, name, key, value, scope)
				cloud.seed(name, key, value, scope)
			end
			extras.SimulateError = function(_, name, message, count, scope)
				local id = if name == "*" then "*" else storeId(name, scope)
				simulatedErrors[id] = {
					message = message or "502: API Services rejected request",
					remaining = count or 1,
				}
			end
			extras.SimulateOutage = function(_, count, message)
				simulatedErrors["*"] = {
					message = message or "502: API Services rejected request with error. HTTP 503 (Service Unavailable)",
					remaining = count or math.huge,
				}
			end
			extras.SimulateThrottle = function(_, count)
				simulatedErrors["*"] = {
					message = "302: DataStore request was added to queue. If request queue fills, further requests will be dropped.",
					remaining = count or 1,
				}
			end
			extras.SimulateLatency = function(_, seconds)
				simulatedLatency = math.max(0, tonumber(seconds) or 0)
			end
			extras.SetBudget = function(_, budget)
				requestBudget = math.max(0, math.floor(tonumber(budget) or 0))
			end
			extras.ClearFaults = function()
				table.clear(simulatedErrors)
				simulatedLatency = 0
				requestBudget = 100
			end
			extras.GetCallCount = function(_, name, scope)
				if name == nil then
					return totalCalls
				end
				return callCounts[storeId(name, scope)] or 0
			end
			extras.GetRequestBudgetForRequestType = function()
				return requestBudget
			end
			extras.Clear = function()
				cloud.clearStores()
				extras.ClearFaults()
				table.clear(callCounts)
				totalCalls = 0
			end

			local memoryExtras = rawget(memoryStoreService, "_state").extras
			memoryExtras.SimulateOutage = function(_, count, message)
				memoryOutage = {
					remaining = count or math.huge,
					message = message or "MemoryStoreService: InternalError (simulated outage)",
				}
			end
			memoryExtras.SimulateLatency = function(_, seconds)
				memoryLatency = math.max(0, tonumber(seconds) or 0)
			end
			memoryExtras.ClearFaults = function()
				memoryOutage = nil
				memoryLatency = 0
			end
			memoryExtras.Clear = function()
				cloud.clearMemory()
				memoryExtras.ClearFaults()
			end
		end

		local runService = registerService("RunService")
		do
			local heartbeat = Signal.new()
			local stepped = Signal.new()
			local renderStepped = Signal.new()
			local preRender = Signal.new()
			local preAnimation = Signal.new()
			local preSimulation = Signal.new()
			local postSimulation = Signal.new()
			local renderBindings = {}
			local extras = rawget(runService, "_state").extras

			extras.Heartbeat = heartbeat
			extras.Stepped = stepped
			extras.RenderStepped = renderStepped
			extras.PreRender = preRender
			extras.PreAnimation = preAnimation
			extras.PreSimulation = preSimulation
			extras.PostSimulation = postSimulation
			extras.BindToRenderStep = function(_, name, priority, fn)
				renderBindings[name] = { priority = tonumber(priority) or 0, fn = fn }
			end
			extras.UnbindFromRenderStep = function(_, name)
				renderBindings[name] = nil
			end
			extras._HasFrameListeners = function(_, serverOnly)
				if
					heartbeat:HasListeners()
					or postSimulation:HasListeners()
					or preSimulation:HasListeners()
					or stepped:HasListeners()
					or preAnimation:HasListeners()
				then
					return true
				end
				return not serverOnly
					and (renderStepped:HasListeners() or preRender:HasListeners() or next(renderBindings) ~= nil)
			end
			extras._RunRenderBindings = function(_, dt)
				local list = {}
				for _, entry in pairs(renderBindings) do
					table.insert(list, entry)
				end
				table.sort(list, function(a, b)
					return a.priority < b.priority
				end)
				for i = 1, #list do
					scheduler.spawn(list[i].fn, dt)
				end
			end
			extras.IsServer = function()
				return runContext == "server"
			end
			extras.IsClient = function()
				return runContext == "client"
			end
			extras.IsRunMode = function()
				return false
			end
			extras.IsEdit = function()
				return false
			end
			extras.IsStudio = function()
				return true
			end
			extras.IsRunning = function()
				return true
			end
			extras.Step = function(_, dt)
				scheduler.stepFrame(dt or (1 / 60))
			end

			scheduler.bindRunService(runService)
		end

		local httpService = registerService("HttpService")
		do
			local mocks = {}
			local requests = {}
			local httpLatency = 0
			local timeouts = {}
			local extras = rawget(httpService, "_state").extras

			local function normalizeMockResponse(resp, req)
				if type(resp) == "function" then
					resp = resp(req)
				end
				if type(resp) == "string" then
					return { Success = true, StatusCode = 200, StatusMessage = "OK", Body = resp, Headers = {} }
				end
				if type(resp) == "table" and resp.Success == nil and resp.StatusCode == nil then
					return {
						Success = true,
						StatusCode = 200,
						StatusMessage = "OK",
						Body = host.jsonEncode(resp),
						Headers = { ["content-type"] = "application/json" },
					}
				end
				return deepClone(resp)
			end

			extras.JSONEncode = function(_, val)
				local json, problem = host.jsonEncode(val)
				return if problem then error(problem, 0) else json
			end
			extras.JSONDecode = function(_, str)
				local value, problem = host.jsonDecode(str)
				return if problem then error(problem, 0) else value
			end
			extras.UrlEncode = function(_, text)
				return (string.gsub(text, "%W", function(char)
					return string.format("%%%02X", string.byte(char))
				end))
			end
			extras.GenerateGUID = function(_, wrapBraces)
				return host.generateGuid(wrapBraces)
			end
			extras.MockResponse = function(_, urlPattern, response)
				table.insert(mocks, { pattern = urlPattern, response = response })
			end
			extras.MockRoute = function(_, urlPattern, response)
				table.insert(mocks, { pattern = urlPattern, response = response })
			end
			extras.SimulateTimeout = function(_, urlPattern, count)
				table.insert(timeouts, {
					pattern = urlPattern or "",
					remaining = count or 1,
				})
			end
			extras.SimulateLatency = function(_, seconds)
				httpLatency = math.max(0, tonumber(seconds) or 0)
			end
			extras.GetRequests = function()
				return deepClone(requests)
			end
			extras.ClearRequests = function()
				table.clear(requests)
			end
			extras.ClearMocks = function()
				table.clear(mocks)
			end
			extras.ClearFaults = function()
				table.clear(timeouts)
				httpLatency = 0
			end
			local function safePatternMatch(url, pat)
				if pat == "" then
					return true
				end
				if string.find(url, pat, 1, true) ~= nil then
					return true
				end
				local ok, matched = pcall(string.match, url, pat)
				return ok and matched ~= nil
			end

			extras.RequestAsync = function(_, req)
				local url = req.Url or ""
				table.insert(requests, {
					Url = url,
					Method = req.Method or "GET",
					Body = req.Body,
					Headers = deepClone(req.Headers),
					Timestamp = scheduler.now(),
				})
				if httpLatency > 0 and coroutine.running() ~= nil then
					scheduler.wait(httpLatency)
				end
				for i = #timeouts, 1, -1 do
					local t = timeouts[i]
					local matches = safePatternMatch(url, t.pattern)
					if matches and t.remaining > 0 then
						if t.remaining ~= math.huge then
							t.remaining -= 1
						end
						if t.remaining == 0 then
							table.remove(timeouts, i)
						end
						error("HttpError: Timedout (" .. tostring(url) .. ")", 2)
					end
				end
				for i = #mocks, 1, -1 do
					if safePatternMatch(url, mocks[i].pattern) then
						return normalizeMockResponse(mocks[i].response, req)
					end
				end
				error("HttpService: no mock response registered for URL: " .. tostring(url), 2)
			end
			extras.GetAsync = function(self, url)
				local res = self:RequestAsync({ Url = url, Method = "GET" })
				if not res.Success then
					error("HTTP " .. tostring(res.StatusCode or 500), 2)
				end
				return res.Body or ""
			end
			extras.PostAsync = function(self, url, body)
				local res = self:RequestAsync({ Url = url, Method = "POST", Body = body })
				if not res.Success then
					error("HTTP " .. tostring(res.StatusCode or 500), 2)
				end
				return res.Body or ""
			end
		end

		local marketplaceService = registerService("MarketplaceService")
		do
			local ownedPasses = {}
			local promptFinished = Signal.new()
			local promptProductFinished = Signal.new()
			local extras = rawget(marketplaceService, "_state").extras

			extras.PromptGamePassPurchaseFinished = promptFinished
			extras.PromptProductPurchaseFinished = promptProductFinished

			extras.GrantGamePass = function(_, userId, passId)
				ownedPasses[userId] = ownedPasses[userId] or {}
				ownedPasses[userId][passId] = true
			end
			extras.UserOwnsGamePassAsync = function(_, userId, passId)
				return ownedPasses[userId] ~= nil and ownedPasses[userId][passId] == true
			end
			extras.PromptGamePassPurchase = function(_, player, passId)
				promptFinished:Fire(player, passId, false)
			end
			extras.PromptProductPurchase = function(_, player, productId)
				promptProductFinished:Fire(player.UserId, productId, false)
			end
			extras.PromptPurchase = function(_, player, assetId)
				marketplaceService.PromptPurchaseFinished:Fire(player, assetId, false)
			end
			extras.PromptPremiumPurchase = function()
				marketplaceService.PromptPremiumPurchaseFinished:Fire()
			end
			local ownedAssets = {}
			extras.GrantAsset = function(_, player, assetId)
				ownedAssets[player.UserId .. "/" .. assetId] = true
			end
			extras.PlayerOwnsAsset = function(_, player, assetId)
				return ownedAssets[player.UserId .. "/" .. assetId] == true
			end
			extras.PlayerOwnsAssetAsync = extras.PlayerOwnsAsset
			local products = {}
			extras.SetProductInfo = function(_, id, info)
				products[id] = info
			end
			extras.GetProductInfo = function(_, id)
				local info = products[id]
				if info == nil then
					error(
						string.format(
							"rbxtest does not know product %s. Describe it first: MarketplaceService:SetProductInfo(%s, { Name = ..., PriceInRobux = ... })",
							tostring(id),
							tostring(id)
						),
						0
					)
				end
				return deepClone(info)
			end
			extras.GetProductInfoAsync = extras.GetProductInfo
			extras.SimulateReceipt = function(self, receiptInfo)
				local handler = scheduler.toFunction(rawget(self, "_state").props.ProcessReceipt)
				assert(handler, "MarketplaceService.ProcessReceipt is not set")
				return handler(receiptInfo)
			end
		end

		local messagingService = registerService("MessagingService")
		do
			local topics = {}
			local extras = rawget(messagingService, "_state").extras

			extras.SubscribeAsync = function(_, topic, callback)
				topics[topic] = topics[topic] or Signal.new()
				return topics[topic]:Connect(callback)
			end
			extras.PublishAsync = function(_, topic, data)
				if topics[topic] then
					topics[topic]:Fire({ Data = deepClone(data), Sent = 1700000000 + scheduler.now() })
				end
			end
		end

		local debrisService = registerService("Debris")
		do
			local extras = rawget(debrisService, "_state").extras
			extras.AddItem = function(_, item, lifetime)
				scheduler.delay(lifetime or 10, function()
					if item and item.Destroy then
						item:Destroy()
					end
				end)
			end
		end

		local tweenService = registerService("TweenService")

		local badgeService = registerService("BadgeService")
		do
			local awarded = {}
			local extras = rawget(badgeService, "_state").extras
			extras.AwardBadge = function(_, userId, badgeId)
				awarded[userId] = awarded[userId] or {}
				awarded[userId][badgeId] = true
				return true
			end
			extras.AwardBadgeAsync = extras.AwardBadge
			extras.UserHasBadgeAsync = function(_, userId, badgeId)
				return awarded[userId] ~= nil and awarded[userId][badgeId] == true
			end
			extras.CheckUserBadgesAsync = function(_, userId, badgeIds)
				local owned = {}
				for i = 1, #badgeIds do
					if extras.UserHasBadgeAsync(nil, userId, badgeIds[i]) then
						table.insert(owned, badgeIds[i])
					end
				end
				return owned
			end
			extras.GetBadgeInfoAsync = function(_, badgeId)
				return { Name = "Badge " .. tostring(badgeId), Description = "", IconImageId = 0, IsEnabled = true }
			end
		end

		local userInputService = registerService("UserInputService")
		do
			local pressedKeys = {}
			local lastInputType = DataTypes.Enum.UserInputType.Keyboard
			local inputBegan = Signal.new()
			local inputEnded = Signal.new()
			local inputChanged = Signal.new()
			local lastInputChanged = Signal.new()
			local gamepadConnected = Signal.new()
			local gamepadDisconnected = Signal.new()
			local windowFocused = Signal.new()
			local windowFocusReleased = Signal.new()
			local touchTapInWorld = Signal.new()
			local st = rawget(userInputService, "_state")
			local extras = st.extras

			st.props.TouchEnabled = false
			st.props.GamepadEnabled = false
			st.props.KeyboardEnabled = true
			st.props.MouseEnabled = true
			st.props.VREnabled = false
			st.props.AccelerometerEnabled = false
			st.props.GyroscopeEnabled = false
			st.props.MouseIconEnabled = true
			st.props.ModalEnabled = false
			st.props.MouseBehavior = DataTypes.Enum.MouseBehavior.Default
			st.props.PreferredInput = DataTypes.Enum.PreferredInput.KeyboardAndMouse

			extras.InputBegan = inputBegan
			extras.InputEnded = inputEnded
			extras.InputChanged = inputChanged
			extras.LastInputTypeChanged = lastInputChanged
			extras.GamepadConnected = gamepadConnected
			extras.GamepadDisconnected = gamepadDisconnected
			extras.WindowFocused = windowFocused
			extras.WindowFocusReleased = windowFocusReleased
			extras.TouchTapInWorld = touchTapInWorld
			extras.IsKeyDown = function(_, keyCode)
				return pressedKeys[keyCode] == true
			end
			extras.IsMouseButtonPressed = function()
				return false
			end
			extras.IsGamepadButtonDown = function()
				return false
			end
			extras.GetConnectedGamepads = function()
				return {}
			end
			extras.GetGamepadConnected = function()
				return false
			end
			extras.GetGamepadState = function()
				return {}
			end
			extras.GetStringForKeyCode = function(_, keyCode)
				if type(keyCode) == "table" and keyCode.Name then
					return keyCode.Name
				end
				return tostring(keyCode or "")
			end
			extras.GetImageForKeyCode = function()
				return ""
			end
			extras.GetMouseLocation = function()
				return DataTypes.Vector2.zero
			end
			extras.GetFocusedTextBox = function()
				return nil
			end
			extras.GetLastInputType = function()
				return lastInputType
			end
			extras.PressKey = function(_, keyCode, gameProcessed)
				pressedKeys[keyCode] = true
				lastInputType = DataTypes.Enum.UserInputType.Keyboard
				inputBegan:Fire({
					KeyCode = keyCode,
					UserInputType = DataTypes.Enum.UserInputType.Keyboard,
					UserInputState = DataTypes.Enum.UserInputState.Begin,
				}, gameProcessed == true)
			end
			extras.ReleaseKey = function(_, keyCode, gameProcessed)
				pressedKeys[keyCode] = nil
				inputEnded:Fire({
					KeyCode = keyCode,
					UserInputType = DataTypes.Enum.UserInputType.Keyboard,
					UserInputState = DataTypes.Enum.UserInputState.End,
				}, gameProcessed == true)
			end
		end

		local contextActionService = registerService("ContextActionService")
		do
			local boundActions = {}
			local extras = rawget(contextActionService, "_state").extras
			extras.BindAction = function(_, actionName, fn)
				boundActions[actionName] = fn
			end
			extras.BindActionAtPriority = function(_, actionName, fn)
				boundActions[actionName] = fn
			end
			extras.UnbindAction = function(_, actionName)
				boundActions[actionName] = nil
			end
			extras.TriggerAction = function(_, actionName, state, inputObj)
				local fn = boundActions[actionName]
				assert(fn ~= nil, "ContextActionService: unbound action " .. tostring(actionName))
				return fn(actionName, state or DataTypes.Enum.UserInputState.Begin, inputObj or {})
			end
		end

		local analyticsService = registerService("AnalyticsService")
		do
			local events = {}
			local extras = rawget(analyticsService, "_state").extras
			extras.LogCustomEvent = function(_, player, eventName, value, customFields)
				table.insert(events, {
					Kind = "Custom",
					Player = player,
					EventName = eventName,
					Value = value,
					CustomFields = deepClone(customFields),
				})
			end
			extras.LogEconomyEvent = function(_, player, flowType, currencyType, amount, endingBalance, transactionType, itemSku, customFields)
				table.insert(events, {
					Kind = "Economy",
					Player = player,
					FlowType = flowType,
					CurrencyType = currencyType,
					Amount = amount,
					EndingBalance = endingBalance,
					TransactionType = transactionType,
					ItemSku = itemSku,
					CustomFields = deepClone(customFields),
				})
			end
			extras.LogFunnelStepEvent = function(_, player, funnelName, funnelSessionId, step, stepName, customFields)
				table.insert(events, {
					Kind = "Funnel",
					Player = player,
					FunnelName = funnelName,
					FunnelSessionId = funnelSessionId,
					Step = step,
					StepName = stepName,
					CustomFields = deepClone(customFields),
				})
			end
			extras.LogOnboardingFunnelStepEvent = function(_, player, step, stepName, customFields)
				table.insert(events, {
					Kind = "OnboardingFunnel",
					Player = player,
					Step = step,
					StepName = stepName,
					CustomFields = deepClone(customFields),
				})
			end
			extras.GetLoggedEvents = function()
				return table.clone(events)
			end
			extras.ClearEvents = function()
				table.clear(events)
			end
		end

		local teleportService = registerService("TeleportService")
		do
			local teleports = {}
			local extras = rawget(teleportService, "_state").extras
			extras.TeleportInitFailed = Signal.new()
			extras.LocalPlayerArrivedFromTeleport = Signal.new()
			extras.TeleportAsync = function(_, placeId, players, options)
				local record = { PlaceId = placeId, Players = table.clone(players), Options = options }
				table.insert(teleports, record)
				return { PrivateServerId = "", ReservedServerAccessCode = "" }
			end
			extras.Teleport = function(_, placeId, player, teleportData)
				table.insert(teleports, { PlaceId = placeId, Players = { player }, Data = teleportData })
			end
			extras.TeleportToPlaceInstance = function(_, placeId, jobId, player, _spawnName, teleportData)
				table.insert(teleports, { PlaceId = placeId, JobId = jobId, Players = { player }, Data = teleportData })
			end
			extras.TeleportPartyAsync = function(_, placeId, players, teleportData)
				table.insert(teleports, { PlaceId = placeId, Players = table.clone(players), Data = teleportData })
				return "party-" .. #teleports
			end
			extras.TeleportToPrivateServer = function(_, placeId, accessCode, players, _spawnName, teleportData)
				table.insert(teleports, {
					PlaceId = placeId,
					ReservedServerAccessCode = accessCode,
					Players = table.clone(players),
					Data = teleportData,
				})
			end
			local reserved = 0
			extras.ReserveServer = function()
				reserved += 1
				return "access-code-" .. reserved, "private-server-" .. reserved
			end
			extras.ReserveServerAsync = extras.ReserveServer
			extras.GetTeleports = function()
				return table.clone(teleports)
			end
			extras.ClearTeleports = function()
				table.clear(teleports)
			end
		end

		local policyService = registerService("PolicyService")
		do
			local overrides = {}
			local extras = rawget(policyService, "_state").extras
			extras.SetPolicyForPlayer = function(_, player, policy)
				overrides[player.UserId] = deepClone(policy)
			end
			extras.GetPolicyInfoForPlayerAsync = function(_, player)
				if overrides[player.UserId] then
					return deepClone(overrides[player.UserId])
				end
				return {
					ArePaidRandomItemsRestricted = false,
					AllowedExternalLinkReferences = {},
					IsPaidItemTradingAllowed = true,
					IsSubjectToChinaPolicies = false,
					AreAdsAllowed = true,
				}
			end
		end

		local localizationService = services["LocalizationService"]
		do
			local st = rawget(localizationService, "_state")
			st.props.RobloxLocaleId = "en-us"
			st.props.SystemLocaleId = "en-us"
			st.extras.GetCountryRegionForPlayerAsync = function()
				return "US"
			end
			st.extras.GetTranslatorForPlayerAsync = function()
				return {
					LocaleId = st.props.RobloxLocaleId,
					FormatByKey = function(_, key)
						return tostring(key)
					end,
				}
			end
		end

		local logService = registerService("LogService")
		do
			local history = {}
			local messageOut = Signal.new()
			local extras = rawget(logService, "_state").extras
			extras.MessageOut = messageOut
			extras.GetLogHistory = function()
				return table.clone(history)
			end
			extras._Emit = function(_, msg, msgType)
				local entry = {
					message = tostring(msg),
					messageType = msgType or DataTypes.Enum.MessageType.MessageOutput,
					timestamp = math.floor(1700000000 + scheduler.now()),
				}
				table.insert(history, entry)
				if #history > 500 then
					table.remove(history, 1)
				end
				messageOut:Fire(entry.message, entry.messageType)
			end
		end

		local statsService = registerService("Stats")
		do
			local st = rawget(statsService, "_state")
			st.props.DataSendKbps = 0
			st.props.DataReceiveKbps = 0
			st.props.HeartbeatTimeMs = 1
			st.props.InstanceCount = 0
			st.extras.GetTotalMemoryUsageMb = function()
				return 128
			end
			st.extras.GetMemoryUsageMbForTag = function()
				return 0
			end
		end

		local physicsService = registerService("PhysicsService")
		do
			local groups = { Default = true }
			local collidable = {}
			local extras = rawget(physicsService, "_state").extras
			extras.RegisterCollisionGroup = function(_, name)
				groups[name] = true
			end
			extras.UnregisterCollisionGroup = function(_, name)
				if name ~= "Default" then
					groups[name] = nil
				end
			end
			extras.RenameCollisionGroup = function(_, from, to)
				if groups[from] and from ~= "Default" then
					groups[from], groups[to] = nil, true
					for pair, isCollidable in table.clone(collidable) do
						local a, b = string.match(pair, "^(.*)::(.*)$")
						if a == from or b == from then
							collidable[pair] = nil
							collidable[(if a == from then to else a) .. "::" .. (if b == from then to else b)] = isCollidable
						end
					end
				end
			end
			extras.IsCollisionGroupRegistered = function(_, name)
				return groups[name] == true
			end
			extras.GetMaxCollisionGroups = function()
				return 32
			end
			extras.GetRegisteredCollisionGroups = function()
				local out = {}
				for name in pairs(groups) do
					table.insert(out, { name = name })
				end
				return out
			end
			extras.CollisionGroupSetCollidable = function(_, a, b, state)
				collidable[a .. "::" .. b] = state == true
				collidable[b .. "::" .. a] = state == true
			end
			extras.CollisionGroupsAreCollidable = function(_, a, b)
				local v = collidable[a .. "::" .. b]
				if v == nil then
					return true
				end
				return v
			end
		end

		local guiService = registerService("GuiService")
		do
			local st = rawget(guiService, "_state")
			st.props.SelectedObject = nil
			st.props.TopbarInset = DataTypes.Rect.new(0, 0, 0, 58)
			st.props.AutoSelectGuiEnabled = true
			st.props.GuiNavigationEnabled = true
			st.extras.MenuOpened = Signal.new()
			st.extras.MenuClosed = Signal.new()
			st.extras.GetGuiInset = function()
				return DataTypes.Vector2.new(0, 58), DataTypes.Vector2.zero
			end
			st.extras.IsTenFootInterface = function()
				return false
			end
		end

		local proximityPromptService = registerService("ProximityPromptService")
		do
			local st = rawget(proximityPromptService, "_state")
			st.props.Enabled = true
			st.props.MaxPromptsVisible = 16
			st.extras.PromptShown = Signal.new()
			st.extras.PromptHidden = Signal.new()
			st.extras.PromptTriggered = Signal.new()
			st.extras.PromptTriggerEnded = Signal.new()
			st.extras.PromptButtonHoldBegan = Signal.new()
			st.extras.PromptButtonHoldEnded = Signal.new()
		end

		local gamepadService = registerService("GamepadService")
		do
			local st = rawget(gamepadService, "_state")
			st.props.GamepadCursorEnabled = false
			st.extras.EnableGamepadCursor = function()
				st.props.GamepadCursorEnabled = true
			end
			st.extras.DisableGamepadCursor = function()
				st.props.GamepadCursorEnabled = false
			end
		end

		local vrService = registerService("VRService")
		do
			local st = rawget(vrService, "_state")
			st.props.VREnabled = false
		end

		local textService = registerService("TextService")
		do
			local extras = rawget(textService, "_state").extras
			extras.GetTextSize = function(_, text, fontSize)
				local s = tostring(text or "")
				local sz = fontSize or 14
				return DataTypes.Vector2.new(#s * sz * 0.55, sz)
			end
			extras.GetTextBoundsAsync = function(_, params)
				local s = tostring(params and params.Text or "")
				local sz = (params and params.Size) or 14
				return DataTypes.Vector2.new(#s * sz * 0.55, sz)
			end
			extras.FilterStringAsync = function(_, text)
				return {
					GetNonChatStringForBroadcastAsync = function()
						return tostring(text or "")
					end,
					GetNonChatStringForUserAsync = function()
						return tostring(text or "")
					end,
				}
			end
		end

		local contentProvider = registerService("ContentProvider")
		do
			rawget(contentProvider, "_state").extras.PreloadAsync = function() end
		end

		local reflectionService = registerService("ReflectionService")
		do
			local extras = rawget(reflectionService, "_state").extras
			extras.GetPropertiesOfClass = function()
				return {}
			end
			extras.GetClasses = function()
				return {}
			end
			extras.GetClass = function()
				return nil
			end
		end

		local groupService = registerService("GroupService")
		do
			rawget(groupService, "_state").extras.GetGroupInfoAsync = function(_, groupId)
				return { Id = groupId, Name = "Group_" .. tostring(groupId), Roles = {} }
			end
			rawget(groupService, "_state").extras.GetGroupsAsync = function()
				return {}
			end
		end

		local userService = registerService("UserService")
		do
			rawget(userService, "_state").extras.GetUserInfosByUserIdsAsync = function(_, ids)
				local out = {}
				for i = 1, #ids do
					local id = ids[i]
					local uname = playersService:GetNameFromUserIdAsync(id)
					table.insert(out, {
						Id = id,
						Username = uname,
						DisplayName = uname,
						HasVerifiedBadge = false,
					})
				end
				return out
			end
		end

		do
			local starterGui = services["StarterGui"]
			local extras = rawget(starterGui, "_state").extras
			extras.SetCore = function() end
			extras.SetCoreGuiEnabled = function() end
			extras.GetCoreGuiEnabled = function()
				return true
			end
		end

		do
			local soundService = services["SoundService"]
			rawget(soundService, "_state").extras.PlayLocalSound = function() end
		end

		local gameState = rawget(gameInst, "_state")
		gameState.props.JobId = "rbxtest-local-job"
		gameState.props.PlaceId = 0
		gameState.props.GameId = 0
		gameState.props.CreatorId = 0
		gameState.props.CreatorType = DataTypes.Enum.CreatorType.User
		gameState.props.PrivateServerId = ""
		gameState.props.PrivateServerOwnerId = 0

		local gameLoaded = Signal.new()
		local gameExtras = gameState.extras
		gameExtras.Loaded = gameLoaded
		gameExtras.IsLoaded = function()
			return true
		end
		gameExtras.Workspace = workspaceInst
		gameExtras.FindService = function(_, serviceName)
			if serviceName == nil then
				error("Argument 1 missing or nil", 0)
			end
			local svc = services[serviceName]
			if
				svc == nil
				and (type(serviceName) ~= "string" or (host.strictInstances and not InstanceModule.isService(serviceName)))
			then
				error("'" .. tostring(serviceName) .. "' is not a valid Service name", 0)
			end
			return svc
		end
		gameExtras.GetService = function(self, serviceName)
			return gameExtras.FindService(self, serviceName) or registerService(serviceName)
		end
		gameExtras.BindToClose = function(_, fn)
			table.insert(closeCallbacks, fn)
		end
		gameExtras._StartClosing = function()
			local threads = {}
			for i = 1, #closeCallbacks do
				local co = scheduler.spawn(closeCallbacks[i])
				table.insert(threads, co)
			end
			return threads
		end
		gameExtras.TriggerBindToClose = function(_, maxBudget)
			local budget = maxBudget or 30
			local threads = gameExtras._StartClosing()
			local elapsed = 0
			local step = 0.05
			while elapsed < budget do
				local alive = false
				for i = 1, #threads do
					if coroutine.status(threads[i]) ~= "dead" then
						alive = true
						break
					end
				end
				if not alive then
					break
				end
				scheduler.advance(step)
				elapsed += step
			end
			for i = 1, #threads do
				if coroutine.status(threads[i]) == "dead" then
					continue
				end
				scheduler.cancel(threads[i])
			end
		end

		local function mountTree(tree)
			if not tree then
				return
			end
			if tree.class_name == "DataModel" then
				local children = tree.children or {}
				for i = 1, #children do
					local svcNode = children[i]
					local className = if InstanceModule.isService(svcNode.class_name)
						then svcNode.class_name
						else svcNode.name
					local targetSvc = services[className] or registerService(className)
					InstanceModule.setReferent(svcNode.referent, targetSvc)
					InstanceModule.applyProperties(targetSvc, svcNode.properties)
					if svcNode.children then
						for j = 1, #svcNode.children do
							InstanceModule.hydrateVirtualNode(svcNode.children[j], targetSvc)
						end
					end
				end
			else
				InstanceModule.hydrateVirtualNode(tree, replicatedStorage)
			end
		end

		mountTree(virtualTree)
		InstanceModule.resolveReferences()

		return {
			game = gameInst,
			workspace = workspaceInst,
			Players = playersService,
			DataStore = dataStoreService,
			MemoryStore = memoryStoreService,
			RunService = runService,
			CollectionService = collectionService,
			HttpService = httpService,
			MarketplaceService = marketplaceService,
			MessagingService = messagingService,
			UserInputService = userInputService,
			ContextActionService = contextActionService,
			AnalyticsService = analyticsService,
			TeleportService = teleportService,
			PolicyService = policyService,
			LogService = logService,
			ReplicatedStorage = replicatedStorage,
			ServerStorage = serverStorage,
			ServerScriptService = serverScriptService,
			SetContext = function(_, ctx)
				runContext = ctx
			end,
		}
	end

	return createDataModel
end
