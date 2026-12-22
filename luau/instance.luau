return function(Signal, DataTypes, scheduler)
	local CLASS_PARENTS = {
		ModuleScript = "LuaSourceContainer",
		Script = "BaseScript",
		LocalScript = "Script",
		BaseScript = "LuaSourceContainer",
		LuaSourceContainer = "Instance",
		IntValue = "ValueBase",
		NumberValue = "ValueBase",
		StringValue = "ValueBase",
		BoolValue = "ValueBase",
		ObjectValue = "ValueBase",
		Color3Value = "ValueBase",
		Vector3Value = "ValueBase",
		CFrameValue = "ValueBase",
		ValueBase = "Instance",
		Part = "BasePart",
		MeshPart = "BasePart",
		UnionOperation = "BasePart",
		Seat = "BasePart",
		SpawnLocation = "BasePart",
		WedgePart = "BasePart",
		TrussPart = "BasePart",
		BasePart = "PVInstance",
		Model = "PVInstance",
		WorldModel = "PVInstance",
		Workspace = "WorldRoot",
		WorldRoot = "Model",
		PVInstance = "Instance",
		Frame = "GuiObject",
		TextLabel = "GuiObject",
		TextButton = "GuiButton",
		ImageLabel = "GuiObject",
		ImageButton = "GuiButton",
		ScrollingFrame = "GuiObject",
		TextBox = "GuiObject",
		GuiButton = "GuiObject",
		GuiObject = "GuiBase2d",
		ScreenGui = "LayerCollector",
		BillboardGui = "LayerCollector",
		SurfaceGui = "LayerCollector",
		LayerCollector = "GuiBase2d",
		PlayerGui = "BasePlayerGui",
		BasePlayerGui = "Instance",
		GuiBase2d = "GuiBase",
		GuiBase = "Instance",
		UIListLayout = "UIGridStyleLayout",
		UIGridLayout = "UIGridStyleLayout",
		UIGridStyleLayout = "UILayout",
		UILayout = "UIBase",
		UIPadding = "UIComponent",
		UIScale = "UIComponent",
		UICorner = "UIComponent",
		UIStroke = "UIComponent",
		UIComponent = "UIBase",
		UIBase = "Instance",
		PointLight = "Light",
		SpotLight = "Light",
		SurfaceLight = "Light",
		Light = "Instance",
		Decal = "FaceInstance",
		Texture = "FaceInstance",
		FaceInstance = "Instance",
		Tool = "BackpackItem",
		HopperBin = "BackpackItem",
		BackpackItem = "Instance",
		Motor6D = "JointInstance",
		Weld = "JointInstance",
		JointInstance = "Instance",
		BallSocketConstraint = "Constraint",
		HingeConstraint = "Constraint",
		WeldConstraint = "Instance",
		Constraint = "Instance",
		UnreliableRemoteEvent = "BaseRemoteEvent",
		RemoteEvent = "BaseRemoteEvent",
		BaseRemoteEvent = "Instance",
	}

	local VALUE_DEFAULTS = {
		IntValue = 0,
		NumberValue = 0,
		StringValue = "",
		BoolValue = false,
		Color3Value = DataTypes.Color3.new(0, 0, 0),
		Vector3Value = DataTypes.Vector3.zero,
		CFrameValue = DataTypes.CFrame.identity,
	}

	local InstanceModule = {}
	local collectionHook = nil
	local playerFinderHook = nil
	local localPlayerHook = nil
	local nextDebugId = 0

	function InstanceModule.setCollectionHook(hook)
		collectionHook = hook
	end

	function InstanceModule.setPlayerFinder(hook)
		playerFinderHook = hook
	end

	function InstanceModule.setLocalPlayerFinder(hook)
		localPlayerHook = hook
	end

	local function isA(className, target)
		if className == target or target == "Instance" then
			return true
		end
		local cur = CLASS_PARENTS[className]
		while cur do
			if cur == target then
				return true
			end
			cur = CLASS_PARENTS[cur]
		end
		return false
	end

	local InstanceMethods = {}

	function InstanceMethods:IsA(className)
		local state = rawget(self, "_state")
		return isA(state.className, className)
	end

	function InstanceMethods:GetChildren()
		local state = rawget(self, "_state")
		return table.clone(state.children)
	end

	function InstanceMethods:GetDescendants()
		local out = {}
		local function walk(node)
			local children = rawget(node, "_state").children
			for i = 1, #children do
				local child = children[i]
				table.insert(out, child)
				walk(child)
			end
		end
		walk(self)
		return out
	end

	function InstanceMethods:FindFirstChild(name, recursive)
		local children = rawget(self, "_state").children
		for i = 1, #children do
			if rawget(children[i], "_state").name == name then
				return children[i]
			end
		end
		if recursive then
			for i = 1, #children do
				local found = children[i]:FindFirstChild(name, true)
				if found then
					return found
				end
			end
		end
		return nil
	end

	function InstanceMethods:FindFirstChildOfClass(className)
		local children = rawget(self, "_state").children
		for i = 1, #children do
			if rawget(children[i], "_state").className == className then
				return children[i]
			end
		end
		return nil
	end

	function InstanceMethods:FindFirstChildWhichIsA(className, recursive)
		local children = rawget(self, "_state").children
		for i = 1, #children do
			if children[i]:IsA(className) then
				return children[i]
			end
		end
		if recursive then
			for i = 1, #children do
				local found = children[i]:FindFirstChildWhichIsA(className, true)
				if found then
					return found
				end
			end
		end
		return nil
	end

	function InstanceMethods:FindFirstAncestor(name)
		local cur = rawget(self, "_state").parent
		while cur do
			if rawget(cur, "_state").name == name then
				return cur
			end
			cur = rawget(cur, "_state").parent
		end
		return nil
	end

	function InstanceMethods:FindFirstAncestorOfClass(className)
		local cur = rawget(self, "_state").parent
		while cur do
			if rawget(cur, "_state").className == className then
				return cur
			end
			cur = rawget(cur, "_state").parent
		end
		return nil
	end

	function InstanceMethods:FindFirstAncestorWhichIsA(className)
		local cur = rawget(self, "_state").parent
		while cur do
			if cur:IsA(className) then
				return cur
			end
			cur = rawget(cur, "_state").parent
		end
		return nil
	end

	function InstanceMethods:WaitForChild(name, timeout)
		local existing = self:FindFirstChild(name)
		if existing then
			return existing
		end
		local thread = coroutine.running()
		assert(thread ~= nil, "WaitForChild must be called inside a coroutine")

		local resolved = false
		local conn
		local timerThread = nil

		conn = self.ChildAdded:Connect(function(child)
			if not resolved and rawget(child, "_state").name == name then
				resolved = true
				conn:Disconnect()
				if timerThread then
					scheduler.cancel(timerThread)
				end
				scheduler.resumeThread(thread, child)
			end
		end)

		if timeout ~= nil then
			timerThread = scheduler.delay(timeout, function()
				if not resolved then
					resolved = true
					conn:Disconnect()
					scheduler.resumeThread(thread, nil)
				end
			end)
		end

		return coroutine.yield()
	end

	function InstanceMethods:IsAncestorOf(descendant)
		if type(descendant) ~= "table" or not rawget(descendant, "_state") then
			return false
		end
		local cur = rawget(descendant, "_state").parent
		while cur do
			if cur == self then
				return true
			end
			cur = rawget(cur, "_state").parent
		end
		return false
	end

	function InstanceMethods:IsDescendantOf(ancestor)
		if type(ancestor) ~= "table" or not rawget(ancestor, "_state") then
			return false
		end
		return ancestor:IsAncestorOf(self)
	end

	function InstanceMethods:GetFullName()
		local parts = {}
		local cur = self
		while cur do
			local st = rawget(cur, "_state")
			if st.className == "DataModel" then
				break
			end
			table.insert(parts, 1, st.name)
			cur = st.parent
		end
		return table.concat(parts, ".")
	end

	function InstanceMethods:GetDebugId()
		return rawget(self, "_state").debugId
	end

	function InstanceMethods:GetPivot()
		local st = rawget(self, "_state")
		if st.props.CFrame ~= nil then
			return st.props.CFrame
		end
		if st.props.WorldPivot ~= nil then
			return st.props.WorldPivot
		end
		if st.props.PrimaryPart ~= nil then
			return st.props.PrimaryPart:GetPivot()
		end
		local part = self:FindFirstChildWhichIsA("BasePart", true)
		if part then
			return part:GetPivot()
		end
		return DataTypes.CFrame.identity
	end

	function InstanceMethods:PivotTo(targetCf)
		local st = rawget(self, "_state")
		if isA(st.className, "BasePart") then
			st.props.CFrame = targetCf
			st.props.Position = targetCf.Position
			return
		end
		local oldPivot = self:GetPivot()
		st.props.WorldPivot = targetCf
		local delta = targetCf * oldPivot:Inverse()
		for _, desc in ipairs(self:GetDescendants()) do
			if desc:IsA("BasePart") then
				local dSt = rawget(desc, "_state")
				local nextCf = delta * (dSt.props.CFrame or DataTypes.CFrame.identity)
				dSt.props.CFrame = nextCf
				dSt.props.Position = nextCf.Position
			end
		end
	end

	function InstanceMethods:GetBoundingBox()
		return self:GetPivot(), DataTypes.Vector3.new(4, 4, 4)
	end

	function InstanceMethods:GetExtentsSize()
		return DataTypes.Vector3.new(4, 4, 4)
	end

	function InstanceMethods:SetAttribute(key, value)
		local state = rawget(self, "_state")
		state.attributes[key] = value
		state.attributeChanged:Fire(key)
		local specific = state.attrSignals[key]
		if specific then
			specific:Fire()
		end
	end

	function InstanceMethods:GetAttribute(key)
		return rawget(self, "_state").attributes[key]
	end

	function InstanceMethods:GetAttributes()
		return table.clone(rawget(self, "_state").attributes)
	end

	function InstanceMethods:GetAttributeChangedSignal(key)
		local state = rawget(self, "_state")
		if not state.attrSignals[key] then
			state.attrSignals[key] = Signal.new()
		end
		return state.attrSignals[key]
	end

	function InstanceMethods:GetPropertyChangedSignal(propName)
		local state = rawget(self, "_state")
		if not state.propSignals[propName] then
			state.propSignals[propName] = Signal.new()
		end
		return state.propSignals[propName]
	end

	function InstanceMethods:AddTag(tag)
		if collectionHook then
			collectionHook:AddTag(self, tag)
		else
			rawget(self, "_state").tags[tag] = true
		end
	end

	function InstanceMethods:RemoveTag(tag)
		if collectionHook then
			collectionHook:RemoveTag(self, tag)
		else
			rawget(self, "_state").tags[tag] = nil
		end
	end

	function InstanceMethods:HasTag(tag)
		return rawget(self, "_state").tags[tag] == true
	end

	function InstanceMethods:GetTags()
		local out = {}
		for tag in pairs(rawget(self, "_state").tags) do
			table.insert(out, tag)
		end
		return out
	end

	function InstanceMethods:ClearAllChildren()
		local children = self:GetChildren()
		for i = 1, #children do
			children[i]:Destroy()
		end
	end

	function InstanceMethods:Destroy()
		local state = rawget(self, "_state")
		if state.destroyed or state.destroyingInProgress then
			return
		end
		state.destroyingInProgress = true
		state.destroying:Fire()
		for tag in pairs(table.clone(state.tags)) do
			self:RemoveTag(tag)
		end
		local children = table.clone(state.children)
		for i = 1, #children do
			children[i]:Destroy()
		end
		self.Parent = nil
		state.destroyed = true
		state.destroyingInProgress = false
		state.changed:Destroy()
		state.childAdded:Destroy()
		state.childRemoved:Destroy()
		state.descendantAdded:Destroy()
		state.descendantRemoving:Destroy()
		state.ancestryChanged:Destroy()
		state.attributeChanged:Destroy()
		state.destroying:Destroy()
		for _, sig in pairs(state.propSignals) do
			sig:Destroy()
		end
		table.clear(state.propSignals)
		for _, sig in pairs(state.attrSignals) do
			sig:Destroy()
		end
		table.clear(state.attrSignals)
		for _, extra in pairs(state.extras) do
			if type(extra) == "table" and getmetatable(extra) ~= nil and rawget(getmetatable(extra), "__rbxtype") == "RBXScriptSignal" then
				extra:Destroy()
			end
		end
	end

	function InstanceMethods:Clone()
		local state = rawget(self, "_state")
		if state.props.Archivable == false then
			return nil
		end
		local copy = InstanceModule.new(state.className)
		local copyState = rawget(copy, "_state")
		copyState.name = state.name
		copyState.source = state.source
		copyState.sourcePath = state.sourcePath
		for k, v in pairs(state.props) do
			copyState.props[k] = v
		end
		for k, v in pairs(state.attributes) do
			copyState.attributes[k] = v
		end
		for tag in pairs(state.tags) do
			copy:AddTag(tag)
		end
		for i = 1, #state.children do
			local clonedChild = state.children[i]:Clone()
			if clonedChild ~= nil then
				clonedChild.Parent = copy
			end
		end
		return copy
	end

	local function fireDescendantRemoved(ancestor, descendant)
		local cur = ancestor
		while cur do
			local st = rawget(cur, "_state")
			st.descendantRemoving:Fire(descendant)
			cur = st.parent
		end
	end

	local function fireSubtreeDescendantRemoved(ancestor, node)
		fireDescendantRemoved(ancestor, node)
		local children = rawget(node, "_state").children
		for i = 1, #children do
			fireSubtreeDescendantRemoved(ancestor, children[i])
		end
	end

	local function fireDescendantAdded(ancestor, descendant)
		local cur = ancestor
		while cur do
			local st = rawget(cur, "_state")
			st.descendantAdded:Fire(descendant)
			cur = st.parent
		end
	end

	local function fireSubtreeDescendantAdded(ancestor, node)
		fireDescendantAdded(ancestor, node)
		local children = rawget(node, "_state").children
		for i = 1, #children do
			fireSubtreeDescendantAdded(ancestor, children[i])
		end
	end

	local function isInDataModel(node)
		local cur = node
		while cur do
			local st = rawget(cur, "_state")
			if st.className == "DataModel" then
				return true
			end
			cur = st.parent
		end
		return false
	end

	local function notifyCollectionSubtree(node, entered)
		if not collectionHook or not collectionHook._OnWorldPresenceChanged then
			return
		end
		collectionHook:_OnWorldPresenceChanged(node, entered)
		local children = rawget(node, "_state").children
		for i = 1, #children do
			notifyCollectionSubtree(children[i], entered)
		end
	end
	local function fireAncestry(node, child, newParent)
		rawget(node, "_state").ancestryChanged:Fire(child, newParent)
		local children = rawget(node, "_state").children
		for i = 1, #children do
			fireAncestry(children[i], child, newParent)
		end
	end

	local InstanceMT = {
		__rbxtype = "Instance",
		__tostring = function(self)
			return rawget(self, "_state").name
		end,
		__index = function(self, key)
			local state = rawget(self, "_state")
			if key == "Name" then
				return state.name
			elseif key == "ClassName" then
				return state.className
			elseif key == "Parent" then
				return state.parent
			elseif key == "Source" and isA(state.className, "LuaSourceContainer") then
				return state.source or ""
			elseif key == "Changed" then
				return state.changed
			elseif key == "ChildAdded" then
				return state.childAdded
			elseif key == "ChildRemoved" then
				return state.childRemoved
			elseif key == "DescendantAdded" then
				return state.descendantAdded
			elseif key == "DescendantRemoving" then
				return state.descendantRemoving
			elseif key == "AncestryChanged" then
				return state.ancestryChanged
			elseif key == "AttributeChanged" then
				return state.attributeChanged
			elseif key == "Destroying" then
				return state.destroying
			elseif state.className == "Attachment" and (key == "WorldCFrame" or key == "WorldPosition") then
				local localCf = state.props.CFrame or DataTypes.CFrame.identity
				local parent = state.parent
				local worldCf = if parent and parent:IsA("BasePart")
					then (parent.CFrame or DataTypes.CFrame.identity) * localCf
					else localCf
				if key == "WorldPosition" then
					return worldCf.Position
				end
				return worldCf
			end

			local custom = state.extras[key]
			if custom ~= nil then
				return custom
			end

			local prop = state.props[key]
			if prop ~= nil then
				return prop
			end

			local method = InstanceMethods[key]
			if method ~= nil then
				return method
			end

			local children = state.children
			for i = 1, #children do
				if rawget(children[i], "_state").name == key then
					return children[i]
				end
			end

			return nil
		end,
		__newindex = function(self, key, value)
			local state = rawget(self, "_state")
			if key == "Name" then
				state.name = tostring(value)
				state.changed:Fire("Name")
				if state.propSignals.Name then
					state.propSignals.Name:Fire()
				end
				return
			elseif key == "Parent" then
				if state.destroyed and value ~= nil then
					error(
						"The Parent property of "
							.. state.name
							.. " is locked, current parent: NULL, new parent "
							.. tostring(value),
						2
					)
				end
				local oldParent = state.parent
				if oldParent == value then
					return
				end
				local wasInGame = isInDataModel(self)
				if oldParent then
					local oldChildren = rawget(oldParent, "_state").children
					for i = 1, #oldChildren do
						if oldChildren[i] == self then
							table.remove(oldChildren, i)
							break
						end
					end
					rawget(oldParent, "_state").childRemoved:Fire(self)
					fireSubtreeDescendantRemoved(oldParent, self)
				end
				state.parent = value
				if value then
					table.insert(rawget(value, "_state").children, self)
					rawget(value, "_state").childAdded:Fire(self)
					fireSubtreeDescendantAdded(value, self)
				end
				fireAncestry(self, self, value)
				local nowInGame = isInDataModel(self)
				if wasInGame ~= nowInGame then
					notifyCollectionSubtree(self, nowInGame)
				end
				state.changed:Fire("Parent")
				if state.propSignals.Parent then
					state.propSignals.Parent:Fire()
				end
				return
			elseif key == "Source" then
				state.source = tostring(value)
				return
			end

			state.props[key] = value
			if isA(state.className, "BasePart") or state.className == "Attachment" then
				if key == "CFrame" and value ~= nil then
					state.props.Position = value.Position
				elseif key == "Position" and value ~= nil then
					local prev = state.props.CFrame or DataTypes.CFrame.identity
					local _, _, _, r00, r01, r02, r10, r11, r12, r20, r21, r22 = prev:GetComponents()
					state.props.CFrame = DataTypes.CFrame.new(
						value.X, value.Y, value.Z,
						r00, r01, r02, r10, r11, r12, r20, r21, r22
					)
				elseif state.className == "Attachment" and key == "WorldCFrame" and value ~= nil then
					local parent = state.parent
					local localCf = if parent and parent:IsA("BasePart")
						then (parent.CFrame or DataTypes.CFrame.identity):Inverse() * value
						else value
					state.props.CFrame = localCf
					state.props.Position = localCf.Position
				elseif state.className == "Attachment" and key == "WorldPosition" and value ~= nil then
					local parent = state.parent
					local localPos = if parent and parent:IsA("BasePart")
						then (parent.CFrame or DataTypes.CFrame.identity):PointToObjectSpace(value)
						else value
					state.props.Position = localPos
					state.props.CFrame = DataTypes.CFrame.new(localPos.X, localPos.Y, localPos.Z)
				end
			elseif state.className == "Lighting" then
				if key == "ClockTime" and type(value) == "number" then
					local wrapped = value % 24
					if wrapped ~= wrapped then
						wrapped = 0
					end
					state.props.ClockTime = wrapped
					local totalSec = math.floor(wrapped * 3600 + 0.5) % 86400
					local hh = math.floor(totalSec / 3600)
					local mm = math.floor((totalSec % 3600) / 60)
					local ss = totalSec % 60
					state.props.TimeOfDay = string.format("%02d:%02d:%02d", hh, mm, ss)
				elseif key == "TimeOfDay" and type(value) == "string" then
					local hh, mm, ss = string.match(value, "^(%d+):(%d+):?(%d*)$")
					if hh and mm then
						local h = tonumber(hh) or 0
						local m = tonumber(mm) or 0
						local s = tonumber(ss) or 0
						local ct = (h + m / 60 + s / 3600) % 24
						state.props.ClockTime = ct
						local totalSec = math.floor(ct * 3600 + 0.5) % 86400
						state.props.TimeOfDay = string.format(
							"%02d:%02d:%02d",
							math.floor(totalSec / 3600),
							math.floor((totalSec % 3600) / 60),
							totalSec % 60
						)
					end
				end
			end
			if key == "Value" and isA(state.className, "ValueBase") then
				state.changed:Fire(value)
			else
				state.changed:Fire(key)
			end
			if state.propSignals[key] then
				state.propSignals[key]:Fire()
			end
		end,
	}

	local function attachBuiltins(inst, className)
		local state = rawget(inst, "_state")
		state.props.Archivable = true
		if VALUE_DEFAULTS[className] ~= nil then
			state.props.Value = VALUE_DEFAULTS[className]
		end

		if isA(className, "Light") then
			state.props.Enabled = true
			state.props.Brightness = 1
			state.props.Range = 8
			state.props.Color = DataTypes.Color3.new(1, 1, 1)
		elseif isA(className, "LayerCollector") then
			state.props.Enabled = true
			state.props.ResetOnSpawn = true
			state.props.IgnoreGuiInset = false
			state.props.DisplayOrder = 0
			state.props.AbsolutePosition = DataTypes.Vector2.zero
			state.props.AbsoluteSize = DataTypes.Vector2.new(1920, 1080)
			state.props.AbsoluteRotation = 0
		elseif isA(className, "GuiObject") then
			state.props.Visible = true
			state.props.Active = false
			state.props.Selectable = isA(className, "GuiButton") or className == "TextBox"
			state.props.ClipsDescendants = false
			state.props.ZIndex = 1
			state.props.LayoutOrder = 0
			state.props.Position = DataTypes.UDim2.new()
			state.props.Size = DataTypes.UDim2.new()
			state.props.AnchorPoint = DataTypes.Vector2.zero
			state.props.Rotation = 0
			state.props.AbsolutePosition = DataTypes.Vector2.zero
			state.props.AbsoluteSize = DataTypes.Vector2.new(100, 100)
			state.props.AbsoluteRotation = 0
			state.props.BackgroundColor3 = DataTypes.Color3.new(1, 1, 1)
			state.props.BackgroundTransparency = 0
			state.props.BorderSizePixel = 1
			state.props.BorderColor3 = DataTypes.Color3.new(0, 0, 0)
			state.extras.InputBegan = Signal.new()
			state.extras.InputEnded = Signal.new()
			state.extras.InputChanged = Signal.new()
			state.extras.MouseEnter = Signal.new()
			state.extras.MouseLeave = Signal.new()
			state.extras.MouseMoved = Signal.new()
			state.extras.SelectionGained = Signal.new()
			state.extras.SelectionLost = Signal.new()
			if isA(className, "GuiButton") then
				state.extras.Activated = Signal.new()
				state.extras.MouseButton1Click = Signal.new()
				state.extras.MouseButton1Down = Signal.new()
				state.extras.MouseButton1Up = Signal.new()
				state.extras.MouseButton2Click = Signal.new()
				state.extras.MouseButton2Down = Signal.new()
				state.extras.MouseButton2Up = Signal.new()
			end
			if className == "TextLabel" or className == "TextButton" or className == "TextBox" then
				state.props.Text = ""
				state.props.TextSize = 14
				state.props.TextTransparency = 0
				state.props.TextColor3 = DataTypes.Color3.new(0, 0, 0)
				state.props.TextBounds = DataTypes.Vector2.zero
				state.props.TextFits = true
				state.props.TextScaled = false
				state.props.TextWrapped = false
				state.props.RichText = false
				if className == "TextBox" then
					state.extras.FocusLost = Signal.new()
					state.extras.Focused = Signal.new()
				end
			elseif className == "ImageLabel" or className == "ImageButton" then
				state.props.Image = ""
				state.props.ImageColor3 = DataTypes.Color3.new(1, 1, 1)
				state.props.ImageTransparency = 0
				state.props.ImageRectOffset = DataTypes.Vector2.zero
				state.props.ImageRectSize = DataTypes.Vector2.zero
			elseif className == "ScrollingFrame" then
				state.props.CanvasPosition = DataTypes.Vector2.zero
				state.props.CanvasSize = DataTypes.UDim2.new(0, 0, 2, 0)
				state.props.AbsoluteCanvasSize = DataTypes.Vector2.new(100, 200)
				state.props.AbsoluteWindowSize = DataTypes.Vector2.new(100, 100)
			end
		elseif className == "UIListLayout" then
			state.props.Padding = DataTypes.UDim.new(0, 0)
			state.props.FillDirection = DataTypes.Enum.FillDirection.Vertical
			state.props.HorizontalAlignment = DataTypes.Enum.HorizontalAlignment.Left
			state.props.VerticalAlignment = DataTypes.Enum.VerticalAlignment.Top
			state.props.SortOrder = DataTypes.Enum.SortOrder.LayoutOrder
			state.props.AbsoluteContentSize = DataTypes.Vector2.zero
		elseif className == "UIPadding" then
			state.props.PaddingTop = DataTypes.UDim.new(0, 0)
			state.props.PaddingBottom = DataTypes.UDim.new(0, 0)
			state.props.PaddingLeft = DataTypes.UDim.new(0, 0)
			state.props.PaddingRight = DataTypes.UDim.new(0, 0)
		elseif className == "UIScale" then
			state.props.Scale = 1
		elseif className == "UICorner" then
			state.props.CornerRadius = DataTypes.UDim.new(0, 8)
		elseif className == "UIStroke" then
			state.props.Thickness = 1
			state.props.Transparency = 0
			state.props.Color = DataTypes.Color3.new(0, 0, 0)
			state.props.Enabled = true
		elseif className == "Sound" then
			state.props.SoundId = ""
			state.props.Volume = 0.5
			state.props.PlaybackSpeed = 1
			state.props.TimePosition = 0
			state.props.TimeLength = 0
			state.props.IsLoaded = true
			state.props.IsPlaying = false
			state.props.Looped = false
			state.extras.Ended = Signal.new()
			state.extras.Loaded = Signal.new()
			state.extras.Played = Signal.new()
			state.extras.Stopped = Signal.new()
			state.extras.Play = function(self)
				local st = rawget(self, "_state")
				st.props.IsPlaying = true
				st.extras.Played:Fire(st.props.SoundId)
			end
			state.extras.Stop = function(self)
				local st = rawget(self, "_state")
				st.props.IsPlaying = false
				st.props.TimePosition = 0
				st.extras.Stopped:Fire(st.props.SoundId)
			end
			state.extras.Pause = function(self)
				rawget(self, "_state").props.IsPlaying = false
			end
			state.extras.Resume = function(self)
				rawget(self, "_state").props.IsPlaying = true
			end
		elseif isA(className, "FaceInstance") then
			state.props.Transparency = 0
		elseif className == "ParticleEmitter" then
			state.props.Enabled = true
			state.props.Rate = 20
			state.extras.Emit = function() end
			state.extras.Clear = function() end
		elseif className == "Trail" then
			state.props.Enabled = true
			state.extras.Clear = function() end
		elseif className == "Beam" or className == "Highlight" then
			state.props.Enabled = true
		elseif className == "ProximityPrompt" then
			state.props.Enabled = true
			state.props.ActionText = "Interact"
			state.props.ObjectText = ""
			state.props.MaxActivationDistance = 10
			state.props.HoldDuration = 0
			state.extras.Triggered = Signal.new()
			state.extras.TriggerEnded = Signal.new()
			state.extras.PromptButtonHoldBegan = Signal.new()
			state.extras.PromptButtonHoldEnded = Signal.new()
			state.extras.PromptShown = Signal.new()
			state.extras.PromptHidden = Signal.new()
		elseif className == "Tool" then
			state.props.Enabled = true
			state.props.CanBeDropped = true
			state.props.RequiresHandle = true
			state.extras.Equipped = Signal.new()
			state.extras.Unequipped = Signal.new()
			state.extras.Activated = Signal.new()
			state.extras.Deactivated = Signal.new()
		elseif isA(className, "JointInstance") then
			state.props.Enabled = true
			state.props.Part0 = nil
			state.props.Part1 = nil
			state.props.C0 = DataTypes.CFrame.identity
			state.props.C1 = DataTypes.CFrame.identity
		elseif isA(className, "Constraint") or className == "WeldConstraint" then
			state.props.Enabled = true
		elseif className == "Attachment" then
			state.props.CFrame = DataTypes.CFrame.identity
			state.props.Position = DataTypes.Vector3.zero
		elseif className == "InputContext" then
			state.props.Enabled = true
			state.props.Priority = 1000
			state.props.Sink = false
		elseif className == "InputAction" then
			state.props.Enabled = true
			state.props.Type = DataTypes.Enum.InputActionType.Bool
			local currentState = false
			local pressedSig = Signal.new()
			local releasedSig = Signal.new()
			local stateChangedSig = Signal.new()
			state.extras.Pressed = pressedSig
			state.extras.Released = releasedSig
			state.extras.StateChanged = stateChangedSig
			state.extras.GetState = function()
				return currentState
			end
			state.extras.Fire = function(_, nextState)
				currentState = nextState
				stateChangedSig:Fire(nextState)
				if nextState == true then
					pressedSig:Fire()
				elseif nextState == false then
					releasedSig:Fire()
				end
			end
		elseif className == "InputBinding" then
			state.props.KeyCode = DataTypes.Enum.KeyCode.Unknown
			state.props.Scale = 1
			state.props.ResponseThreshold = 0.5
			state.props.PressedThreshold = 0.5
			state.props.ReleasedThreshold = 0.2
			state.extras.Fire = function(self, nextState)
				local parent = rawget(self, "_state").parent
				if parent and parent.ClassName == "InputAction" and parent.Fire then
					parent:Fire(nextState)
				end
			end
		elseif className == "LocalScript" then
			state.props.RunContext = DataTypes.Enum.RunContext.Client
			state.props.Enabled = true
			state.props.Disabled = false
		elseif className == "Script" then
			state.props.RunContext = DataTypes.Enum.RunContext.Legacy
			state.props.Enabled = true
			state.props.Disabled = false
		end

		if className == "RemoteEvent" or className == "UnreliableRemoteEvent" then
			local onServerEvent = Signal.new()
			local onClientEvent = Signal.new()
			local clientCalls = {}
			local serverCalls = {}
			local HISTORY_LIMIT = 512

			local function isInstanceValue(v)
				return type(v) == "table" and rawget(v, "_state") ~= nil
			end

			local function makeRecord(player, all, ...)
				local packed = table.pack(...)
				local weak = setmetatable({}, { __mode = "v" })
				for i = 1, packed.n do
					if isInstanceValue(packed[i]) then
						weak[i] = packed[i]
						packed[i] = nil
					end
				end
				if isInstanceValue(player) then
					weak.player = player
				end
				return { strong = packed, weak = weak, all = all }
			end

			local function materialize(record)
				local args = { n = record.strong.n }
				for i = 1, record.strong.n do
					local v = record.strong[i]
					if v == nil then
						v = record.weak[i]
					end
					args[i] = v
				end
				return { player = record.weak.player, all = record.all, args = args }
			end

			local function push(list, record)
				table.insert(list, record)
				if #list > HISTORY_LIMIT then
					table.remove(list, 1)
				end
			end

			state.extras.OnServerEvent = onServerEvent
			state.extras.OnClientEvent = onClientEvent

			state.extras.FireServer = function(_, ...)
				local sender = if localPlayerHook then localPlayerHook() else nil
				push(serverCalls, makeRecord(sender, false, ...))
				onServerEvent:Fire(sender, ...)
			end

			state.extras.FireFromClient = function(_, player, ...)
				push(serverCalls, makeRecord(player, false, ...))
				onServerEvent:Fire(player, ...)
			end

			state.extras.FireClient = function(_, player, ...)
				push(clientCalls, makeRecord(player, false, ...))
				onClientEvent:Fire(...)
			end

			state.extras.FireAllClients = function(_, ...)
				push(clientCalls, makeRecord(nil, true, ...))
				onClientEvent:Fire(...)
			end

			state.extras.GetClientCalls = function(_, player)
				local out = {}
				for i = 1, #clientCalls do
					local entry = materialize(clientCalls[i])
					if player == nil or entry.all or entry.player == player then
						table.insert(out, entry)
					end
				end
				return out
			end

			state.extras.GetServerCalls = function()
				local out = {}
				for i = 1, #serverCalls do
					table.insert(out, materialize(serverCalls[i]))
				end
				return out
			end

			state.extras.ClearHistory = function()
				table.clear(clientCalls)
				table.clear(serverCalls)
			end
		elseif className == "RemoteFunction" then
			state.extras.InvokeFromClient = function(self, player, ...)
				local handler = rawget(self, "_state").props.OnServerInvoke
				assert(type(handler) == "function", "RemoteFunction.OnServerInvoke is not assigned")
				return handler(player, ...)
			end

			state.extras.InvokeServer = function(self, ...)
				local handler = rawget(self, "_state").props.OnServerInvoke
				assert(type(handler) == "function", "RemoteFunction.OnServerInvoke is not assigned")
				return handler(nil, ...)
			end

			state.extras.InvokeClient = function(self, player, ...)
				local handler = rawget(self, "_state").props.OnClientInvoke
				assert(type(handler) == "function", "RemoteFunction.OnClientInvoke is not assigned")
				return handler(...)
			end
		elseif className == "BindableEvent" then
			local ev = Signal.new()
			state.extras.Event = ev
			state.extras.Fire = function(_, ...)
				ev:Fire(...)
			end
		elseif className == "BindableFunction" then
			state.extras.Invoke = function(self, ...)
				local handler = rawget(self, "_state").props.OnInvoke
				assert(type(handler) == "function", "BindableFunction.OnInvoke is not assigned")
				return handler(...)
			end
		elseif className == "DataStoreOptions" then
			state.props.AllScopes = false
			state.extras.SetExperimentalFeatures = function() end
		elseif className == "DataStoreGetOptions" then
			state.props.UseCache = true
		elseif className == "DataStoreSetOptions" or className == "DataStoreIncrementOptions" then
			local meta = {}
			state.extras.SetMetadata = function(_, m)
				meta = m or {}
			end
			state.extras.GetMetadata = function()
				return meta
			end
		elseif className == "TeleportOptions" then
			local tpData = nil
			state.props.ShouldReserveServer = false
			state.props.ReservedServerAccessCode = ""
			state.props.ServerInstanceId = ""
			state.extras.SetTeleportData = function(_, d)
				tpData = d
			end
			state.extras.GetTeleportData = function()
				return tpData
			end
		elseif isA(className, "BasePart") then
			state.props.Position = DataTypes.Vector3.zero
			state.props.CFrame = DataTypes.CFrame.identity
			state.props.Size = DataTypes.Vector3.new(4, 1, 2)
			state.props.Anchored = false
			state.props.CanCollide = true
			state.props.CanTouch = true
			state.props.CanQuery = true
			state.props.CollisionGroup = "Default"
			state.props.Transparency = 0
			state.props.LocalTransparencyModifier = 0
			state.props.Reflectance = 0
			state.props.Massless = false
			state.props.CastShadow = true
			state.props.Color = DataTypes.Color3.fromRGB(163, 162, 165)
			state.props.AssemblyLinearVelocity = DataTypes.Vector3.zero
			state.props.AssemblyAngularVelocity = DataTypes.Vector3.zero
			local netOwner = nil
			state.extras.CanSetNetworkOwnership = function(self)
				local anchored = rawget(self, "_state").props.Anchored
				return not anchored, if anchored then "Anchored" else ""
			end
			state.extras.SetNetworkOwner = function(_, owner)
				netOwner = owner
			end
			state.extras.SetNetworkOwnershipAuto = function()
				netOwner = nil
			end
			state.extras.GetNetworkOwner = function()
				return netOwner
			end
			state.extras.GetJoints = function(self)
				local root = self:FindFirstAncestorOfClass("Model")
					or self:FindFirstAncestorOfClass("Workspace")
					or rawget(self, "_state").parent
				local out = {}
				if not root then
					return out
				end
				local descs = root:GetDescendants()
				for i = 1, #descs do
					local d = descs[i]
					if d:IsA("JointInstance") or d.ClassName == "WeldConstraint" then
						if d.Part0 == self or d.Part1 == self then
							table.insert(out, d)
						end
					end
				end
				return out
			end
		elseif className == "Model" then
			state.props.WorldPivot = DataTypes.CFrame.identity
			state.props.PrimaryPart = nil
			state.props.ModelStreamingMode = DataTypes.Enum.ModelStreamingMode.Default
			local modelScale = 1
			state.extras.GetScale = function()
				return modelScale
			end
			state.extras.ScaleTo = function(_, newScale)
				local s = tonumber(newScale)
				if s and s > 0 then
					modelScale = s
				end
			end
		elseif className == "Humanoid" then
			state.props.Health = 100
			state.props.MaxHealth = 100
			state.props.WalkSpeed = 16
			state.props.JumpPower = 50
			state.props.JumpHeight = 7.2
			state.props.UseJumpPower = true
			state.props.RigType = DataTypes.Enum.HumanoidRigType.R15
			state.props.AutoRotate = true
			state.props.PlatformStand = false
			state.props.RequiresNeck = true
			state.extras.Died = Signal.new()
			state.extras.StateChanged = Signal.new()
			state.extras.TakeDamage = function(self, amount)
				local st = rawget(self, "_state")
				local dmg = tonumber(amount) or 0
				if dmg <= 0 then
					return
				end
				local current = tonumber(st.props.Health) or 100
				if current <= 0 then
					return
				end
				local nextHealth = math.max(0, current - dmg)
				st.props.Health = nextHealth
				st.changed:Fire("Health")
				if st.propSignals.Health then
					st.propSignals.Health:Fire()
				end
				if nextHealth <= 0 then
					st.extras.Died:Fire()
				end
			end
			state.extras.ChangeState = function() end
			state.extras.GetState = function()
				return DataTypes.Enum.HumanoidStateType.Running
			end
			state.extras.SetStateEnabled = function() end
			state.extras.GetStateEnabled = function()
				return true
			end
			state.extras.EquipTool = function(self, tool)
				local parentModel = rawget(self, "_state").parent
				if parentModel and tool then
					self:UnequipTools()
					tool.Parent = parentModel
				end
			end
			state.extras.UnequipTools = function(self)
				local parentModel = rawget(self, "_state").parent
				if parentModel then
					local owner = if playerFinderHook then playerFinderHook(parentModel) else nil
					local backpack = if owner then owner:FindFirstChildOfClass("Backpack") else nil
					for _, child in ipairs(parentModel:GetChildren()) do
						if child:IsA("Tool") then
							child.Parent = backpack
						end
					end
				end
			end
		end
	end

	function InstanceModule.new(className, parent)
		assert(type(className) == "string", "Instance.new expects a className string")
		nextDebugId += 1
		local inst = setmetatable({
			_state = {
				name = className,
				className = className,
				debugId = "inst_" .. tostring(nextDebugId),
				parent = nil,
				children = {},
				props = {},
				attributes = {},
				tags = {},
				extras = {},
				source = nil,
				sourcePath = nil,
				destroyed = false,
				changed = Signal.new(),
				childAdded = Signal.new(),
				childRemoved = Signal.new(),
				descendantAdded = Signal.new(),
				descendantRemoving = Signal.new(),
				ancestryChanged = Signal.new(),
				attributeChanged = Signal.new(),
				destroying = Signal.new(),
				propSignals = {},
				attrSignals = {},
			},
		}, InstanceMT)

		attachBuiltins(inst, className)

		if parent ~= nil then
			inst.Parent = parent
		end
		return inst
	end

	function InstanceModule.hydrateVirtualNode(node, parent)
		local inst = InstanceModule.new(node.class_name)
		local state = rawget(inst, "_state")
		state.name = node.name
		state.source = node.source
		state.sourcePath = node.source_path

		if node.properties then
			for k, v in pairs(node.properties) do
				state.props[k] = DataTypes.deserialize(v)
			end
		end
		if node.attributes then
			for k, v in pairs(node.attributes) do
				state.attributes[k] = DataTypes.deserialize(v)
			end
		end
		if parent ~= nil then
			inst.Parent = parent
		end
		if node.tags then
			for i = 1, #node.tags do
				inst:AddTag(node.tags[i])
			end
		end
		if node.children then
			for i = 1, #node.children do
				InstanceModule.hydrateVirtualNode(node.children[i], inst)
			end
		end
		return inst
	end

	function InstanceModule.fromExisting(existing)
		return existing:Clone()
	end

	return InstanceModule
end
