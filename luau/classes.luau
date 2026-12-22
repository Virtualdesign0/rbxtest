-- Methods and property rules of single classes. They also count for the classes that inherit from
-- them: methods[className][name], getters[className][property](inst) for a property that nothing has
-- set, and setters[className][property](inst, state, value), which takes over an assignment: it
-- stores the value and fires the events, with `change` for the usual ones.
return function(Signal, DataTypes, scheduler, InstanceModule)
	local Enum = DataTypes.Enum
	local CFrame = DataTypes.CFrame
	local methods, getters, setters = {}, {}, {}

	local function stateOf(inst)
		return rawget(inst, "_state")
	end

	local function change(state, key, value)
		state.props[key] = value
		state.changed:Fire(key)
		if state.propSignals[key] then
			state.propSignals[key]:Fire()
		end
	end

	-- Teams and players -------------------------------------------------------------------------

	local function playersOf(inst)
		local game = inst:FindFirstAncestorOfClass("DataModel")
		return if game then game:GetService("Players"):GetPlayers() else {}
	end

	getters.Players = {
		NumPlayers = function(self)
			return #self:GetPlayers()
		end,
	}

	methods.Teams = {
		GetTeams = function(self)
			local teams = {}
			for _, child in self:GetChildren() do
				if child:IsA("Team") then
					table.insert(teams, child)
				end
			end
			return teams
		end,
	}

	methods.Team = {
		GetPlayers = function(self)
			local members = {}
			for _, player in playersOf(self) do
				if player.Team == self then
					table.insert(members, player)
				end
			end
			return members
		end,
	}

	setters.Player = {
		Team = function(self, state, team)
			local old = state.props.Team
			if old == team then
				return
			end
			change(state, "Team", team)
			change(state, "Neutral", team == nil)
			if old then
				old.PlayerRemoved:Fire(self)
			end
			if team then
				change(state, "TeamColor", team.TeamColor)
				team.PlayerAdded:Fire(self)
			end
		end,
	}

	methods.Player = {
		Kick = function(self)
			self.Parent = nil
		end,
		GetRankInGroup = function()
			return 0
		end,
		GetRankInGroupAsync = function(self, groupId)
			return self:GetRankInGroup(groupId)
		end,
		IsInGroup = function(self, groupId)
			return self:GetRankInGroup(groupId) > 0
		end,
		IsInGroupAsync = function(self, groupId)
			return self:IsInGroup(groupId)
		end,
		GetRoleInGroup = function(self, groupId)
			local rank = self:GetRankInGroup(groupId)
			return if rank == 0 then "Guest" elseif rank == 255 then "Owner" else "Member"
		end,
		GetRoleInGroupAsync = function(self, groupId)
			return self:GetRoleInGroup(groupId)
		end,
		IsFriendsWith = function()
			return false
		end,
		IsFriendsWithAsync = function(self, userId)
			return self:IsFriendsWith(userId)
		end,
		GetFriendsOnline = function()
			return {}
		end,
		GetFriendsOnlineAsync = function(self)
			return self:GetFriendsOnline()
		end,
		GetJoinData = function()
			return {}
		end,
		GetNetworkPing = function()
			return 0
		end,
		HasAppearanceLoaded = function(self)
			return self.Character ~= nil
		end,
		DistanceFromCharacter = function(self, point)
			local head = self.Character and self.Character:FindFirstChild("Head")
			return if head then (head.Position - point).Magnitude else 0
		end,
		RequestStreamAroundAsync = function() end,
	}

	-- Models --------------------------------------------------------------------------------------

	local function needPrimaryPart(model, method)
		return model.PrimaryPart
			or error(
				string.format(
					"Model:%s() failed because no PrimaryPart has been set, or the PrimaryPart no longer exists. Please set Model.PrimaryPart before using this.",
					method
				),
				0
			)
	end

	methods.Model = {
		MoveTo = function(self, position)
			self:PivotTo(CFrame.new(position) * self:GetPivot().Rotation)
		end,
		TranslateBy = function(self, delta)
			self:PivotTo(self:GetPivot() + delta)
		end,
		SetPrimaryPartCFrame = function(self, target)
			local primary = needPrimaryPart(self, "SetPrimaryPartCFrame")
			self:PivotTo(target * primary.PivotOffset)
		end,
		GetPrimaryPartCFrame = function(self)
			return needPrimaryPart(self, "GetPrimaryPartCFrame").CFrame
		end,
		-- What holds a character together is a joint, so without them it dies.
		BreakJoints = function(self)
			for _, inst in self:GetDescendants() do
				if inst:IsA("JointInstance") or inst.ClassName == "WeldConstraint" then
					inst:Destroy()
				end
			end
			local humanoid = self:FindFirstChildOfClass("Humanoid")
			if humanoid then
				humanoid.Health = 0
			end
		end,
		AddPersistentPlayer = function() end,
		RemovePersistentPlayer = function() end,
	}

	-- Humanoids -----------------------------------------------------------------------------------

	local StateType = Enum.HumanoidStateType

	local function setHumanoidState(humanoid, new)
		local state = stateOf(humanoid)
		local old = state.humanoidState or StateType.Running
		if old ~= new then
			state.humanoidState = new
			humanoid.StateChanged:Fire(old, new)
		end
	end

	getters.Humanoid = {
		RootPart = function(self)
			return if self.Parent then self.Parent:FindFirstChild("HumanoidRootPart") else nil
		end,
	}

	setters.Humanoid = {
		MaxHealth = function(self, state, value)
			change(state, "MaxHealth", value)
			self.HealthChanged:Fire(self.Health)
		end,
		Health = function(self, state, value)
			if state.isDead then
				value = 0
			end
			local maxHealth = state.props.MaxHealth or 100
			local health = math.max(0, math.min(value, maxHealth))
			if health == state.props.Health or health ~= health then
				return
			end
			state.isDead = health == 0
			change(state, "Health", health)
			self.HealthChanged:Fire(health)
			if state.isDead then
				setHumanoidState(self, StateType.Dead)
				self.Died:Fire()
			end
		end,
	}

	local function hasForceField(humanoid)
		local root = humanoid.RootPart
		if root and root:FindFirstChildOfClass("ForceField") then
			return true
		end
		local parent = humanoid.Parent
		while parent ~= nil and parent.ClassName ~= "Workspace" and parent.ClassName ~= "DataModel" do
			if parent:FindFirstChildOfClass("ForceField") then
				return true
			end
			parent = parent.Parent
		end
		return false
	end

	local walks = setmetatable({}, { __mode = "k" })
	local ARRIVED_WITHIN = 1
	local WALK_TIMEOUT = 8

	local function stopWalking(humanoid)
		if walks[humanoid] then
			scheduler.cancel(walks[humanoid])
			walks[humanoid] = nil
		end
	end

	local function accessoriesOf(humanoid)
		local found = {}
		for _, child in if humanoid.Parent then humanoid.Parent:GetChildren() else {} do
			if child:IsA("Accoutrement") then
				table.insert(found, child)
			end
		end
		return found
	end

	local function animatorOf(parent)
		return parent:FindFirstChildOfClass("Animator") or InstanceModule.new("Animator", parent)
	end

	methods.Humanoid = {
		TakeDamage = function(self, amount)
			if not hasForceField(self) then
				self.Health -= tonumber(amount) or 0
			end
		end,
		-- Goes in a straight line, and arrives all at once.
		MoveTo = function(self, location, part)
			stopWalking(self)
			self.WalkToPoint = location
			self.WalkToPart = part
			local root = self.RootPart
			local way = if root then (location - root.Position) * DataTypes.Vector3.new(1, 0, 1) else DataTypes.Vector3.zero
			local reach = self.WalkSpeed * WALK_TIMEOUT
			local arrives = root ~= nil and way.Magnitude <= reach + ARRIVED_WITHIN
			local seconds = if not arrives then WALK_TIMEOUT elseif reach > 0 then way.Magnitude / self.WalkSpeed else 0
			walks[self] = scheduler.delay(seconds, function()
				walks[self] = nil
				if root and way.Magnitude > 0 then
					local step = if arrives then way else way.Unit * reach
					self.Parent:PivotTo(self.Parent:GetPivot() + step)
				end
				self.MoveToFinished:Fire(arrives)
			end)
		end,
		Move = function(self, direction)
			stopWalking(self)
			change(stateOf(self), "MoveDirection", if direction.Magnitude > 1 then direction.Unit else direction)
		end,
		GetState = function(self)
			return stateOf(self).humanoidState or StateType.Running
		end,
		ChangeState = function(self, new)
			if new == StateType.Dead then
				self.Health = 0
			elseif self:GetStateEnabled(new) then
				setHumanoidState(self, new)
			end
		end,
		GetStateEnabled = function(self, which)
			local disabled = stateOf(self).disabledStates
			return disabled == nil or not disabled[which]
		end,
		SetStateEnabled = function(self, which, isEnabled)
			local state = stateOf(self)
			state.disabledStates = state.disabledStates or {}
			state.disabledStates[which] = not isEnabled
			self.StateEnabledChanged:Fire(which, isEnabled)
		end,
		GetAccessories = accessoriesOf,
		AddAccessory = function(self, accessory)
			accessory.Parent = self.Parent
		end,
		RemoveAccessories = function(self)
			for _, accessory in accessoriesOf(self) do
				accessory:Destroy()
			end
		end,
		ApplyDescription = function(self, description)
			stateOf(self).description = description:Clone()
		end,
		ApplyDescriptionAsync = function(self, description)
			self:ApplyDescription(description)
		end,
		GetAppliedDescription = function(self)
			local description = stateOf(self).description
			return if description then description:Clone() else InstanceModule.new("HumanoidDescription")
		end,
		LoadAnimation = function(self, animation)
			return animatorOf(self):LoadAnimation(animation)
		end,
	}

	methods.AnimationController = { LoadAnimation = methods.Humanoid.LoadAnimation }

	-- `Length` is 0, because rbxtest does not load animations. A test can set it.
	local playing = setmetatable({}, { __mode = "k" })
	methods.Animator = {
		LoadAnimation = function(self, animation)
			local track = InstanceModule.new("AnimationTrack")
			track.Name = animation.Name
			local state = stateOf(track)
			state.props.Animation = animation
			state.props.Speed = 1
			state.animator = self
			return track
		end,
		GetPlayingAnimationTracks = function(self)
			return if playing[self] then table.clone(playing[self]) else {}
		end,
	}

	local function endTrack(track)
		local state = stateOf(track)
		if state.endTimer then
			scheduler.cancel(state.endTimer)
			state.endTimer = nil
		end
		if not state.props.IsPlaying then
			return
		end
		state.props.IsPlaying = false
		local tracks = playing[state.animator]
		table.remove(tracks, table.find(tracks, track))
		track.Stopped:Fire()
		track.Ended:Fire()
	end

	methods.AnimationTrack = {
		Play = function(self, _fadeTime, _weight, speed)
			endTrack(self)
			local state = stateOf(self)
			state.props.Speed = speed or 1
			state.props.IsPlaying = true
			playing[state.animator] = playing[state.animator] or {}
			table.insert(playing[state.animator], self)
			state.animator.AnimationPlayed:Fire(self)
			if not self.Looped and self.Speed ~= 0 then
				state.endTimer = scheduler.delay(self.Length / math.abs(self.Speed), function()
					state.endTimer = nil
					endTrack(self)
				end)
			end
		end,
		Stop = endTrack,
		AdjustSpeed = function(self, speed)
			stateOf(self).props.Speed = speed or 1
		end,
		AdjustWeight = function(self, weight)
			stateOf(self).props.WeightTarget = weight or 1
			stateOf(self).props.WeightCurrent = weight or 1
		end,
		-- Nothing reaches a marker here, but a test can fire the signal.
		GetMarkerReachedSignal = function(self, name)
			local state = stateOf(self)
			state.markers = state.markers or {}
			state.markers[name] = state.markers[name] or Signal.new()
			return state.markers[name]
		end,
	}

	local function sit(self, humanoid)
		change(stateOf(self), "Occupant", humanoid)
		if humanoid then
			change(stateOf(humanoid), "SeatPart", self)
			humanoid.Sit = true
		end
	end
	methods.Seat = { Sit = sit }
	methods.VehicleSeat = { Sit = sit }

	-- The rest ------------------------------------------------------------------------------------

	methods.Tool = {
		Activate = function(self)
			if self.Enabled then
				self.Activated:Fire()
			end
		end,
		Deactivate = function(self)
			self.Deactivated:Fire()
		end,
	}

	methods.Actor = {
		BindToMessage = function(self, topic, callback)
			local state = stateOf(self)
			state.topics = state.topics or {}
			state.topics[topic] = state.topics[topic] or Signal.new()
			return state.topics[topic]:Connect(callback)
		end,
		BindToMessageParallel = function(self, topic, callback)
			return self:BindToMessage(topic, callback)
		end,
		SendMessage = function(self, topic, ...)
			local topics = stateOf(self).topics
			if topics and topics[topic] then
				scheduler.defer(function(...)
					topics[topic]:Fire(...)
				end, ...)
			end
		end,
	}

	methods.TextBox = {
		CaptureFocus = function(self)
			if not stateOf(self).isFocused then
				stateOf(self).isFocused = true
				self.Focused:Fire()
			end
		end,
		ReleaseFocus = function(self, submitted)
			if stateOf(self).isFocused then
				stateOf(self).isFocused = false
				self.FocusLost:Fire(submitted == true)
			end
		end,
		IsFocused = function(self)
			return stateOf(self).isFocused == true
		end,
	}

	local function tweenGui(self, goals, direction, style, seconds, override, callback)
		local state = stateOf(self)
		if state.guiTween and state.guiTween.PlaybackState == Enum.PlaybackState.Playing then
			if not override then
				return false
			end
			state.guiTween:Cancel()
		end
		local info = DataTypes.TweenInfo.new(
			seconds or 1,
			style or Enum.EasingStyle.Quad,
			direction or Enum.EasingDirection.Out
		)
		state.guiTween = methods.TweenService.Create(nil, self, info, goals)
		if callback then
			state.guiTween.Completed:Connect(function(playbackState)
				local isDone = playbackState == Enum.PlaybackState.Completed
				callback(if isDone then Enum.TweenStatus.Completed else Enum.TweenStatus.Canceled)
			end)
		end
		state.guiTween:Play()
		return true
	end

	methods.GuiObject = {
		TweenPosition = function(self, position, ...)
			return tweenGui(self, { Position = position }, ...)
		end,
		TweenSize = function(self, size, ...)
			return tweenGui(self, { Size = size }, ...)
		end,
		TweenSizeAndPosition = function(self, size, position, ...)
			return tweenGui(self, { Size = size, Position = position }, ...)
		end,
	}

	methods.Lighting = {
		GetMinutesAfterMidnight = function(self)
			return self.ClockTime * 60
		end,
		SetMinutesAfterMidnight = function(self, minutes)
			self.ClockTime = minutes / 60
		end,
	}

	-- Tweens --------------------------------------------------------------------------------------

	local function bounceOut(x)
		if x < 1 / 2.75 then
			return 7.5625 * x * x
		elseif x < 2 / 2.75 then
			return 7.5625 * (x - 1.5 / 2.75) ^ 2 + 0.75
		elseif x < 2.5 / 2.75 then
			return 7.5625 * (x - 2.25 / 2.75) ^ 2 + 0.9375
		end
		return 7.5625 * (x - 2.625 / 2.75) ^ 2 + 0.984375
	end

	-- Each style as it starts slowly ("In"). The other directions are the same curve turned round.
	local EASE_IN = {
		Linear = function(x)
			return x
		end,
		Sine = function(x)
			return 1 - math.cos(x * math.pi / 2)
		end,
		Quad = function(x)
			return x ^ 2
		end,
		Cubic = function(x)
			return x ^ 3
		end,
		Quart = function(x)
			return x ^ 4
		end,
		Quint = function(x)
			return x ^ 5
		end,
		Exponential = function(x)
			return if x <= 0 then 0 else 2 ^ (10 * (x - 1))
		end,
		Circular = function(x)
			return 1 - math.sqrt(1 - x ^ 2)
		end,
		Back = function(x)
			return x * x * (2.70158 * x - 1.70158)
		end,
		Bounce = function(x)
			return 1 - bounceOut(1 - x)
		end,
		Elastic = function(x)
			if x <= 0 or x >= 1 then
				return x
			end
			return -(2 ^ (10 * (x - 1))) * math.sin((x - 1.075) * 2 * math.pi / 0.3)
		end,
	}

	local function ease(alpha, style, direction)
		local x = math.clamp(alpha, 0, 1)
		local easeIn = EASE_IN[style.Name] or error("rbxtest does not simulate " .. tostring(style), 0)
		if direction == Enum.EasingDirection.In then
			return easeIn(x)
		elseif direction == Enum.EasingDirection.Out then
			return 1 - easeIn(1 - x)
		elseif x < 0.5 then
			return easeIn(x * 2) / 2
		end
		return 1 - easeIn((1 - x) * 2) / 2
	end

	local function mix(from, to, alpha)
		local kind = DataTypes.typeof(from)
		if kind == "number" then
			return from + (to - from) * alpha
		elseif kind == "UDim" then
			return DataTypes.UDim.new(mix(from.Scale, to.Scale, alpha), mix(from.Offset, to.Offset, alpha))
		elseif kind == "Rect" then
			return DataTypes.Rect.new(from.Min:Lerp(to.Min, alpha), from.Max:Lerp(to.Max, alpha))
		elseif (type(from) == "table" or type(from) == "vector") and kind ~= "table" and from.Lerp then
			return from:Lerp(to, alpha)
		end
		return if alpha >= 1 then to else from
	end

	-- Which tween moves a property. A newer tween cancels an older one.
	local movedBy = setmetatable({}, { __mode = "k" })

	methods.TweenService = {
		GetValue = function(_, alpha, style, direction)
			return ease(alpha, style, direction)
		end,
		Create = function(_, instance, info, goals)
			for key in goals do
				local ok = pcall(function()
					return instance[key]
				end)
				if not ok then
					error(
						string.format("TweenService:Create no property named '%s' for object '%s'", tostring(key), instance.Name),
						0
					)
				end
			end
			local tween = InstanceModule.new("Tween")
			local state = stateOf(tween)
			state.props.Instance = instance
			state.props.TweenInfo = info
			state.props.PlaybackState = Enum.PlaybackState.Begin
			state.goals = table.clone(goals)
			state.elapsed = 0
			return tween
		end,
	}

	local function setPlaybackState(state, name)
		change(state, "PlaybackState", Enum.PlaybackState[name])
	end

	local function letGo(tween, state)
		local owners = movedBy[state.props.Instance]
		for key in state.goals do
			if owners and owners[key] == tween then
				owners[key] = nil
			end
		end
		if state.thread then
			scheduler.cancel(state.thread)
			state.thread = nil
		end
	end

	local function finish(tween, state, name)
		state.elapsed = 0
		state.starts = nil
		setPlaybackState(state, name)
		tween.Completed:Fire(Enum.PlaybackState[name])
	end

	methods.TweenBase = {
		Play = function(self)
			local state = stateOf(self)
			if state.thread then
				return
			end
			local instance, info = state.props.Instance, state.props.TweenInfo
			movedBy[instance] = movedBy[instance] or {}
			for key in state.goals do
				local other = movedBy[instance][key]
				if other then
					other:Cancel()
				end
				movedBy[instance][key] = self
			end
			if state.starts == nil then
				state.starts = {}
				for key in state.goals do
					state.starts[key] = instance[key]
				end
			end

			local function show(alpha)
				local eased = ease(alpha, info.EasingStyle, info.EasingDirection)
				for key, goal in state.goals do
					instance[key] = if alpha == 1 then goal else mix(state.starts[key], goal, eased)
				end
			end
			-- One round is there, and back again if the tween reverses.
			local round = info.Time * (if info.Reverses then 2 else 1)
			local total = if info.RepeatCount < 0 then math.huge else round * (info.RepeatCount + 1)
			setPlaybackState(state, if state.elapsed < info.DelayTime then "Delayed" else "Playing")
			state.thread = scheduler.spawn(function()
				if state.elapsed < info.DelayTime then
					state.elapsed += scheduler.wait(info.DelayTime - state.elapsed)
					setPlaybackState(state, "Playing")
				end
				while true do
					local left = total - (state.elapsed - info.DelayTime)
					state.elapsed += scheduler.wait(math.min(left, scheduler.frame()))
					local time = state.elapsed - info.DelayTime
					if time >= total - 1e-9 then
						break
					end
					local position = (time % round) / info.Time
					show(if position > 1 then 2 - position else position)
				end
				show(if info.Reverses then 0 else 1)
				state.thread = nil
				letGo(self, state)
				finish(self, state, "Completed")
			end)
		end,
		Pause = function(self)
			local state = stateOf(self)
			if state.thread then
				letGo(self, state)
				setPlaybackState(state, "Paused")
			end
		end,
		Cancel = function(self)
			local state = stateOf(self)
			letGo(self, state)
			if state.starts ~= nil then
				finish(self, state, "Cancelled")
			end
		end,
	}

	return { methods = methods, getters = getters, setters = setters }
end
