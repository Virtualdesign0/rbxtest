-- What Roblox knows about a class. Read once per class and member, and shared by all sandboxes.
local classCache = {}

return function(Signal, DataTypes, scheduler, host, queryDescendants)
	-- Classes whose instances start with another name than their class.
	local DEFAULT_NAMES = {
		BlockMesh = "Mesh",
		CornerWedgePart = "CornerWedge",
		CylinderMesh = "Mesh",
		FileMesh = "Mesh",
		SpecialMesh = "Mesh",
		TrussPart = "Truss",
		WedgePart = "Wedge",
	}

	local function classInfo(className)
		local info = classCache[className]
		if info == nil then
			local found = host.classInfo(className)
			info = {
				known = found ~= nil,
				isService = found ~= nil and found.isService,
				isAbstract = found ~= nil and found.isAbstract,
				ancestors = {},
				members = {},
			}
			for _, ancestor in ipairs(if found then found.ancestors else {}) do
				info.ancestors[ancestor] = true
			end
			classCache[className] = info
		end
		return info
	end

	-- For properties that are never saved, so that the class data has no default for them.
	local ZERO_VALUES = {
		boolean = false,
		number = 0,
		integer = 0,
		string = "",
		CFrame = DataTypes.CFrame.identity,
		UDim2 = DataTypes.UDim2.new(),
		Vector2 = DataTypes.Vector2.zero,
		Vector3 = DataTypes.Vector3.zero,
	}

	local NOT_A_MEMBER = {}
	local function classMember(className, key)
		if type(key) ~= "string" then
			return nil
		end
		local members = classInfo(className).members
		local member = members[key]
		if member == nil then
			local kind, typeName, default = host.classMember(className, key)
			if kind == nil then
				member = NOT_A_MEMBER
			elseif kind == "Alias" then
				member = { kind = kind, name = typeName }
			else
				local value = DataTypes.deserialize(default)
				member = { kind = kind, typeName = typeName, default = if value == nil then ZERO_VALUES[typeName] else value }
			end
			members[key] = member
		end
		return if member == NOT_A_MEMBER then nil else member
	end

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

	-- See classes.luau.
	local classRules = { methods = {}, getters = {}, setters = {} }
	local rulesOf = {}

	function InstanceModule.setClassRules(rules)
		classRules = rules
	end

	local function rulesFor(className)
		local found = rulesOf[className]
		if found == nil then
			found = { methods = {}, getters = {}, setters = {} }
			for kind, rules in found do
				for name, members in classRules[kind] do
					if classInfo(className).ancestors[name] then
						for key, member in members do
							rules[key] = member
						end
					end
				end
				for key, member in classRules[kind][className] or {} do
					rules[key] = member
				end
			end
			rulesOf[className] = found
		end
		return found
	end

	function InstanceModule.setLocalPlayerFinder(hook)
		localPlayerHook = hook
	end

	local function isA(className, target)
		return className == target or target == "Instance" or classInfo(className).ancestors[target] == true
	end

	function InstanceModule.isKnownClass(className)
		return classInfo(className).known
	end

	function InstanceModule.isService(className)
		return classInfo(className).isService
	end

	local function describeInstance(inst)
		local state = rawget(inst, "_state")
		local path = if state.className == "DataModel" then state.name else inst:GetFullName()
		return state.className .. ' "' .. path .. '"'
	end

	local function notAMember(inst, key, level)
		error(tostring(key) .. " is not a valid member of " .. describeInstance(inst), level + 1)
	end

	-- Turns a value into what Roblox stores for this property type, or raises the error Roblox gives.
	local function convertValue(typeName, key, value)
		local actual = DataTypes.typeof(value)
		if typeName == actual then
			return value
		elseif typeName == "number" or typeName == "integer" then
			local number = if actual == "number" or actual == "string" then tonumber(value) else nil
			if number ~= nil then
				-- `math.round` rounds a half away from zero, as Roblox does here.
				return if typeName == "integer" then math.round(number) else number
			end
			typeName = "number"
		elseif typeName == "boolean" then
			if value == nil then
				return false
			elseif actual == "number" then
				return value
			end
		elseif typeName == "string" then
			if actual == "number" then
				return tostring(value)
			end
		elseif typeName == "Instance" then
			if value == nil then
				return nil
			end
		elseif string.sub(typeName, 1, 5) == "Enum." then
			local enum = DataTypes.Enum[string.sub(typeName, 6)]
			local item = nil
			if actual == "EnumItem" and value.EnumType == enum then
				item = value
			elseif actual == "string" then
				item = enum:FromName(value)
			elseif actual == "number" then
				item = enum:FromValue(value)
			end
			if item ~= nil then
				return item
			end
			error(
				string.format("Unable to assign property %s. %s expected, got %s", key, typeName, tostring(value)),
				3
			)
		elseif
			DataTypes[typeName] == nil
			-- These can be nil or come in several forms.
			or typeName == "PhysicalProperties"
			or typeName == "Content"
		then
			return value
		end
		error(string.format("Unable to assign property %s. %s expected, got %s", key, typeName, actual), 3)
	end

	-- Methods that take a name also take a number, but not nil.
	local function toName(value)
		if type(value) == "string" then
			return value
		elseif value == nil then
			error("Argument 1 missing or nil", 0)
		elseif type(value) == "number" then
			return tostring(value)
		end
		error("invalid argument #1 (string expected, got " .. DataTypes.typeof(value) .. ")", 0)
	end

	local InstanceMethods = {}

	function InstanceMethods:IsA(className)
		local state = rawget(self, "_state")
		return isA(state.className, toName(className))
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

	local function findChild(inst, name, recursive)
		local children = rawget(inst, "_state").children
		for i = 1, #children do
			if rawget(children[i], "_state").name == name then
				return children[i]
			end
		end
		if recursive then
			for i = 1, #children do
				local found = findChild(children[i], name, true)
				if found then
					return found
				end
			end
		end
		return nil
	end

	function InstanceMethods:FindFirstChild(name, recursive)
		return findChild(self, toName(name), recursive)
	end

	function InstanceMethods:FindFirstChildOfClass(className)
		className = toName(className)
		local children = rawget(self, "_state").children
		for i = 1, #children do
			if rawget(children[i], "_state").className == className then
				return children[i]
			end
		end
		return nil
	end

	function InstanceMethods:FindFirstChildWhichIsA(className, recursive)
		className = toName(className)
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
		name = toName(name)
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
		className = toName(className)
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
		className = toName(className)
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
		name = toName(name)
		local existing = findChild(self, name)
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

	function InstanceMethods:GetActor()
		return if isA(rawget(self, "_state").className, "Actor") then self else self:FindFirstAncestorWhichIsA("Actor")
	end

	function InstanceMethods:QueryDescendants(selector)
		return queryDescendants(self, toName(selector))
	end

	function InstanceMethods:GetDebugId()
		return rawget(self, "_state").debugId
	end

	-- The smallest box around the parts of a model, turned like `rotation`. Nil without parts.
	local function boxAround(model, rotation)
		local low, high = nil, nil
		for _, part in model:GetDescendants() do
			if isA(rawget(part, "_state").className, "BasePart") then
				local cf = rotation:ToObjectSpace(part.CFrame)
				local half = part.Size / 2
				local reach = cf.XVector:Abs() * half.X + cf.YVector:Abs() * half.Y + cf.ZVector:Abs() * half.Z
				low = if low then low:Min(cf.Position - reach) else cf.Position - reach
				high = if high then high:Max(cf.Position + reach) else cf.Position + reach
			end
		end
		if low == nil then
			return nil, nil
		end
		return rotation * DataTypes.CFrame.new((low + high) / 2), high - low
	end

	function InstanceMethods:GetPivot()
		local st = rawget(self, "_state")
		if isA(st.className, "BasePart") then
			return self.CFrame * self.PivotOffset
		elseif st.props.PrimaryPart ~= nil then
			return st.props.PrimaryPart:GetPivot()
		elseif st.props.WorldPivot ~= nil then
			return st.props.WorldPivot
		end
		return boxAround(self, DataTypes.CFrame.identity) or DataTypes.CFrame.identity
	end

	function InstanceMethods:PivotTo(target)
		local st = rawget(self, "_state")
		if isA(st.className, "BasePart") then
			local cf = target * self.PivotOffset:Inverse()
			st.props.CFrame = cf
			st.props.Position = cf.Position
			return
		end
		local delta = target * self:GetPivot():Inverse()
		st.props.WorldPivot = target
		for _, desc in self:GetDescendants() do
			local child = rawget(desc, "_state")
			if isA(child.className, "BasePart") then
				local cf = delta * desc.CFrame
				child.props.CFrame = cf
				child.props.Position = cf.Position
			elseif child.props.WorldPivot ~= nil then
				child.props.WorldPivot = delta * child.props.WorldPivot
			end
		end
	end

	local function boxRotation(model)
		local primary = rawget(model, "_state").props.PrimaryPart
		return if primary then primary.CFrame.Rotation else DataTypes.CFrame.identity
	end

	function InstanceMethods:GetBoundingBox()
		local center, size = boxAround(self, boxRotation(self))
		if center == nil then
			return self:GetPivot(), DataTypes.Vector3.zero
		end
		return center, size
	end

	function InstanceMethods:GetExtentsSize()
		local _, size = boxAround(self, boxRotation(self))
		return size or DataTypes.Vector3.zero
	end

	local ATTRIBUTE_TYPES = {
		["nil"] = true,
		string = true,
		boolean = true,
		number = true,
		BrickColor = true,
		CFrame = true,
		Color3 = true,
		ColorSequence = true,
		EnumItem = true,
		Font = true,
		NumberRange = true,
		NumberSequence = true,
		Rect = true,
		UDim = true,
		UDim2 = true,
		Vector2 = true,
		Vector3 = true,
	}

	function InstanceMethods:SetAttribute(key, value)
		local state = rawget(self, "_state")
		local typeName = DataTypes.typeof(value)
		if not ATTRIBUTE_TYPES[typeName] then
			error(typeName .. " is not a supported attribute type", 2)
		elseif type(key) ~= "string" or #key > 100 or string.find(key, "^[%w_%-%./]+$") == nil then
			error('"' .. tostring(key) .. '" is not a valid attribute name', 2)
		elseif state.attributes[key] == value then
			return
		end
		state.attributes[key] = value
		state.attributeChanged:Fire(key)
		local specific = state.attrSignals[key]
		if specific then
			specific:Fire()
		end
	end

	function InstanceMethods:GetAttribute(key)
		return rawget(self, "_state").attributes[toName(key)]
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
		if host.strictInstances and classInfo(state.className).known and state.props[propName] == nil then
			local member = classMember(state.className, propName)
			if member == nil or member.kind ~= "Property" then
				error(tostring(propName) .. " is not a valid property name.", 2)
			end
		end
		if not state.propSignals[propName] then
			state.propSignals[propName] = Signal.new()
		end
		return state.propSignals[propName]
	end

	local function needProperty(inst, key)
		local className = rawget(inst, "_state").className
		local member = classMember(className, key)
		if member == nil or member.kind ~= "Property" then
			error(tostring(key) .. " is not a valid property name.", 0)
		end
		return member
	end

	function InstanceMethods:IsPropertyModified(key)
		return self[key] ~= needProperty(self, key).default
	end

	function InstanceMethods:ResetPropertyToDefault(key)
		self[key] = needProperty(self, key).default
	end

	-- Style sheets have no effect in rbxtest.
	function InstanceMethods:GetStyled(key)
		return self[key]
	end
	InstanceMethods.GetStyledPropertyChangedSignal = InstanceMethods.GetPropertyChangedSignal

	function InstanceMethods:AddTag(tag)
		tag = toName(tag)
		if collectionHook then
			collectionHook:AddTag(self, tag)
		else
			rawget(self, "_state").tags[tag] = true
		end
	end

	function InstanceMethods:RemoveTag(tag)
		tag = toName(tag)
		if collectionHook then
			collectionHook:RemoveTag(self, tag)
		else
			rawget(self, "_state").tags[tag] = nil
		end
	end

	function InstanceMethods:HasTag(tag)
		return rawget(self, "_state").tags[toName(tag)] == true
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

	function InstanceMethods:Remove()
		local children = self:GetChildren()
		self.Parent = nil
		for i = 1, #children do
			children[i]:Remove()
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
			if DataTypes.typeof(extra) == "RBXScriptSignal" then
				extra:Destroy()
			end
		end
	end

	local function cloneTree(self, clones)
		local state = rawget(self, "_state")
		if state.props.Archivable == false then
			return nil
		end
		local copy = InstanceModule.new(state.className)
		local copyState = rawget(copy, "_state")
		clones[self] = copy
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
			local clonedChild = cloneTree(state.children[i], clones)
			if clonedChild ~= nil then
				clonedChild.Parent = copy
			end
		end
		return copy
	end

	function InstanceMethods:Clone()
		local clones = {}
		local copy = cloneTree(self, clones)
		-- A property that points into the cloned tree, such as PrimaryPart, points to the clone.
		for _, clone in pairs(clones) do
			local props = rawget(clone, "_state").props
			for key, value in pairs(props) do
				if type(value) == "table" and clones[value] ~= nil then
					props[key] = clones[value]
				end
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

	-- Old names that still work.
	for old, new in
		{
			children = "GetChildren",
			getChildren = "GetChildren",
			isA = "IsA",
			clone = "Clone",
			destroy = "Destroy",
			remove = "Remove",
			findFirstChild = "FindFirstChild",
			isDescendantOf = "IsDescendantOf",
		}
	do
		InstanceMethods[old] = InstanceMethods[new]
	end

	local function setParent(self, state, value)
		if value ~= nil and (type(value) ~= "table" or rawget(value, "_state") == nil) then
			error("Unable to assign property Parent. Instance expected, got " .. DataTypes.typeof(value), 0)
		elseif state.destroyed and value ~= nil then
			error(
				"The Parent property of "
					.. state.name
					.. " is locked, current parent: NULL, new parent "
					.. tostring(value),
				0
			)
		elseif value == self then
			error("Attempt to set " .. self:GetFullName() .. " as its own parent", 0)
		elseif value ~= nil and #state.children > 0 and self:IsAncestorOf(value) then
			error(
				string.format(
					"Attempt to set parent of %s to %s would result in circular reference",
					self:GetFullName(),
					value:GetFullName()
				),
				0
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
	end

	local MAX_NAME_LENGTH = 100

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
			elseif
				(key == "Orientation" or key == "Rotation")
				and (isA(state.className, "BasePart") or state.className == "Attachment")
			then
				local x, y, z = (state.props.CFrame or DataTypes.CFrame.identity):ToOrientation()
				return DataTypes.Vector3.new(math.deg(x), math.deg(y), math.deg(z))
			end

			local custom = state.extras[key]
			if custom ~= nil then
				return custom
			end

			local prop = state.props[key]
			if prop ~= nil then
				return prop
			end

			local method = InstanceMethods[key] or rulesFor(state.className).methods[key]
			if method ~= nil then
				return method
			end

			-- A member of the class wins over a child with the same name.
			local member = classMember(state.className, key)
			if member ~= nil then
				if member.kind == "Property" then
					local getter = rulesFor(state.className).getters[key]
					return if getter then getter(self) else member.default
				elseif member.kind == "Alias" then
					return self[member.name]
				elseif member.kind == "Event" then
					-- Nothing in rbxtest fires this event, but scripts can connect to it and tests can fire it.
					local signal = Signal.new()
					state.extras[key] = signal
					return signal
				elseif member.kind == "Callback" then
					return nil
				end
			end

			local children = state.children
			for i = 1, #children do
				if rawget(children[i], "_state").name == key then
					return children[i]
				end
			end

			if not host.strictInstances then
				return nil
			end
			if member ~= nil then
				error(
					string.format(
						"rbxtest does not simulate %s:%s(). Give the test its own version first: instance.%s = function(self, ...) end",
						state.className,
						key,
						key
					),
					2
				)
			end
			if classInfo(state.className).known then
				notAMember(self, key, 2)
			end
			return nil
		end,
		__newindex = function(self, key, value)
			local state = rawget(self, "_state")
			if key == "Name" then
				local name = string.sub(convertValue("string", key, value), 1, MAX_NAME_LENGTH)
				if name == state.name then
					return
				end
				state.name = name
				state.changed:Fire("Name")
				if state.propSignals.Name then
					state.propSignals.Name:Fire()
				end
				return
			elseif key == "Parent" then
				setParent(self, state, value)
				return
			elseif key == "ClassName" then
				error("Unable to assign property ClassName. Property is read only", 0)
			elseif key == "Source" then
				state.source = tostring(value)
				return
			end

			local member = classMember(state.className, key)
			if member ~= nil and member.kind == "Alias" then
				self[member.name] = value
				return
			elseif member ~= nil and member.kind == "Property" and host.strictInstances then
				value = convertValue(member.typeName, key, value)
				local current = state.props[key]
				if current == nil then
					current = member.default
				end
				if current == value then
					return
				end
				local setter = rulesFor(state.className).setters[key]
				if setter then
					setter(self, state, value)
					return
				end
			elseif member == nil and state.props[key] == nil and host.strictInstances and classInfo(state.className).known then
				notAMember(self, key, 2)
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
				elseif key == "Orientation" or key == "Rotation" then
					state.props[key] = nil
					local position = state.props.Position or DataTypes.Vector3.zero
					state.props.CFrame = DataTypes.CFrame.new(position)
						* DataTypes.CFrame.fromOrientation(math.rad(value.X), math.rad(value.Y), math.rad(value.Z))
				elseif key == "BrickColor" then
					state.props.Color = value.Color
				elseif key == "Color" then
					state.props.BrickColor = DataTypes.BrickColor.new(value)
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

		if isA(className, "LayerCollector") then
			state.props.AbsoluteSize = DataTypes.Vector2.new(1920, 1080)
		elseif isA(className, "GuiObject") then
			state.props.AbsoluteSize = DataTypes.Vector2.new(100, 100)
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
				state.props.TextFits = true
				if className == "TextBox" then
					state.extras.FocusLost = Signal.new()
					state.extras.Focused = Signal.new()
				end
			elseif className == "ScrollingFrame" then
				state.props.AbsoluteCanvasSize = DataTypes.Vector2.new(100, 200)
				state.props.AbsoluteWindowSize = DataTypes.Vector2.new(100, 100)
			end
		elseif className == "UICorner" then
			state.props.CornerRadius = DataTypes.UDim.new(0, 8)
		elseif className == "Sound" then
			state.props.IsLoaded = true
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
		elseif className == "ParticleEmitter" then
			state.extras.Emit = function() end
			state.extras.Clear = function() end
		elseif className == "Trail" then
			state.extras.Clear = function() end
		elseif className == "ProximityPrompt" then
			state.extras.Triggered = Signal.new()
			state.extras.TriggerEnded = Signal.new()
			state.extras.PromptButtonHoldBegan = Signal.new()
			state.extras.PromptButtonHoldEnded = Signal.new()
			state.extras.PromptShown = Signal.new()
			state.extras.PromptHidden = Signal.new()
		elseif className == "Tool" then
			state.extras.Equipped = Signal.new()
			state.extras.Unequipped = Signal.new()
			state.extras.Activated = Signal.new()
			state.extras.Deactivated = Signal.new()
		elseif className == "WeldConstraint" then
			state.props.Enabled = true
		elseif className == "InputAction" then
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
			state.extras.Fire = function(self, nextState)
				local parent = rawget(self, "_state").parent
				if parent and parent.ClassName == "InputAction" and parent.Fire then
					parent:Fire(nextState)
				end
			end
		elseif className == "LocalScript" or className == "Script" then
			state.props.Enabled = true
		end

		-- Tables cross a remote or bindable as copies: without metatables, with string keys next to
		-- no list part, and over a remote without functions.
		local function copyArguments(keepFunctions, ...)
			local seen = {}
			local function copy(value)
				local kind = type(value)
				if kind == "function" or kind == "thread" or (kind == "table" and rawget(value, "_isMock")) then
					return if keepFunctions then value else nil
				elseif kind ~= "table" then
					return value
				end
				if DataTypes.typeof(value) ~= "table" then
					return value
				elseif seen[value] then
					error("tables cannot be cyclic", 0)
				end
				seen[value] = true
				local out = {}
				local length = #value
				if length > 0 then
					for i = 1, length do
						out[i] = copy(value[i])
					end
				else
					for k, v in next, value do
						out[if type(k) == "string" then k else tostring(k)] = copy(v)
					end
				end
				seen[value] = nil
				return out
			end
			local args = table.pack(...)
			for i = 1, args.n do
				args[i] = copy(args[i])
			end
			return table.unpack(args, 1, args.n)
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
				onServerEvent:Fire(sender, copyArguments(false, ...))
			end

			state.extras.FireFromClient = function(_, player, ...)
				push(serverCalls, makeRecord(player, false, ...))
				onServerEvent:Fire(player, copyArguments(false, ...))
			end

			state.extras.FireClient = function(_, player, ...)
				push(clientCalls, makeRecord(player, false, ...))
				onClientEvent:Fire(copyArguments(false, ...))
			end

			state.extras.FireAllClients = function(_, ...)
				push(clientCalls, makeRecord(nil, true, ...))
				onClientEvent:Fire(copyArguments(false, ...))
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
				local handler = scheduler.toFunction(rawget(self, "_state").props.OnServerInvoke)
				assert(handler, "RemoteFunction.OnServerInvoke is not assigned")
				return copyArguments(false, handler(player, copyArguments(false, ...)))
			end

			state.extras.InvokeServer = function(self, ...)
				local handler = scheduler.toFunction(rawget(self, "_state").props.OnServerInvoke)
				assert(handler, "RemoteFunction.OnServerInvoke is not assigned")
				return copyArguments(false, handler(nil, copyArguments(false, ...)))
			end

			state.extras.InvokeClient = function(self, player, ...)
				local handler = scheduler.toFunction(rawget(self, "_state").props.OnClientInvoke)
				assert(handler, "RemoteFunction.OnClientInvoke is not assigned")
				return copyArguments(false, handler(copyArguments(false, ...)))
			end
		elseif className == "BindableEvent" then
			local ev = Signal.new()
			state.extras.Event = ev
			state.extras.Fire = function(_, ...)
				ev:Fire(copyArguments(true, ...))
			end
		elseif className == "BindableFunction" then
			state.extras.Invoke = function(self, ...)
				local handler = scheduler.toFunction(rawget(self, "_state").props.OnInvoke)
				assert(handler, "BindableFunction.OnInvoke is not assigned")
				return copyArguments(true, handler(copyArguments(true, ...)))
			end
		elseif className == "DataStoreOptions" then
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
			state.extras.SetTeleportData = function(_, d)
				tpData = d
			end
			state.extras.GetTeleportData = function()
				return tpData
			end
		elseif isA(className, "BasePart") then
			local netOwner = nil
			state.extras.CanSetNetworkOwnership = function(self)
				local anchored = self.Anchored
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
			state.extras.Died = Signal.new()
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
				name = DEFAULT_NAMES[className] or if isA(className, "ValueBase") then "Value" else className,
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

	-- `Instance.new` as scripts see it.
	function InstanceModule.create(className, parent)
		if
			type(className) ~= "string"
			or (host.strictInstances and (not classInfo(className).known or classInfo(className).isAbstract))
		then
			if className == nil then
				error("Argument 1 missing or nil", 0)
			end
			error('Unable to create an Instance of type "' .. tostring(className) .. '"', 0)
		end
		return InstanceModule.new(className, parent)
	end

	-- References such as PrimaryPart can point to an instance that does not exist yet.
	local referents = {}
	local pendingReferences = {}

	function InstanceModule.applyProperties(inst, properties)
		local props = rawget(inst, "_state").props
		for key, value in pairs(properties or {}) do
			if type(value) == "table" and value.__type == "Ref" then
				table.insert(pendingReferences, { props = props, key = key, id = value.v[1] })
			else
				props[key] = DataTypes.deserialize(value)
			end
		end
		if props.CFrame ~= nil and isA(rawget(inst, "_state").className, "BasePart") then
			props.Position = props.CFrame.Position
		end
		if props.Color ~= nil and props.BrickColor ~= nil then
			props.BrickColor = DataTypes.BrickColor.new(props.Color)
		end
	end

	function InstanceModule.setReferent(id, inst)
		if id ~= nil then
			referents[id] = inst
		end
	end

	function InstanceModule.resolveReferences()
		for _, pending in ipairs(pendingReferences) do
			pending.props[pending.key] = referents[pending.id]
		end
		table.clear(pendingReferences)
		table.clear(referents)
	end

	function InstanceModule.hydrateVirtualNode(node, parent)
		local inst = InstanceModule.new(node.class_name)
		InstanceModule.setReferent(node.referent, inst)
		local state = rawget(inst, "_state")
		state.name = node.name
		state.source = node.source
		state.sourcePath = node.source_path

		InstanceModule.applyProperties(inst, node.properties)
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

	InstanceModule.isInDataModel = isInDataModel

	function InstanceModule.fromExisting(existing)
		return existing:Clone()
	end

	return InstanceModule
end
