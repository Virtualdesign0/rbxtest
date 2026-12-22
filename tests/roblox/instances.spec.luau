describe("class data", function()
	test("gives defaults and names", function()
		expect(Instance.new("Part").Size).toBe(Vector3.new(4, 1.2, 2))
		expect(Instance.new("TextLabel").TextSize).toBe(8)
		expect(Instance.new("StringValue").Name).toBe("Value")
		expect(Instance.new("WedgePart").Name).toBe("Wedge")
		expect(Instance.new("Humanoid").MoveDirection).toBe(Vector3.zero)
		expect(Instance.new("Humanoid").RigType).toBe(Enum.HumanoidRigType.R6)
	end)

	test("knows what does not exist", function()
		local part: any = Instance.new("Part")
		part.Parent = workspace
		expect(function()
			return part.Sise
		end).toThrow('Sise is not a valid member of Part "Workspace.Part"')
		expect(function()
			part.Sise = 1
		end).toThrow("Sise is not a valid member of Part")
		expect(function()
			Instance.new("Prat" :: any)
		end).toThrow('Unable to create an Instance of type "Prat"')
		expect(function()
			game:GetService("PlayerService" :: any)
		end).toThrow("'PlayerService' is not a valid Service name")
		part:Destroy()
	end)

	test("checks and converts property values", function()
		local part: any = Instance.new("Part")
		expect(function()
			part.Position = 5
		end).toThrow("Vector3 expected, got number")
		part.Material = "Ice"
		expect(part.Material).toBe(Enum.Material.Ice)
		part.Name = 5
		expect(part.Name).toBe("5")
	end)

	test("says which method the test has to supply", function()
		local part: any = Instance.new("Part")
		expect(function()
			part:GetTouchingParts()
		end).toThrow("rbxtest does not simulate Part:GetTouchingParts()")
		part.GetTouchingParts = function()
			return {}
		end
		expect(part:GetTouchingParts()).toEqual({})
	end)
end)

describe("instances", function()
	test("Changed only fires for a new value", function()
		local part = Instance.new("Part")
		local count = 0
		part:GetPropertyChangedSignal("Transparency"):Connect(function()
			count += 1
		end)
		part.Transparency = 0
		expect(count).toBe(0)
		part.Transparency = 1
		part.Transparency = 1
		expect(count).toBe(1)
	end)

	test("Clone points references inside the copy at the copy", function()
		local model = Instance.new("Model")
		local part = Instance.new("Part")
		part.Parent = model
		model.PrimaryPart = part
		local copy = model:Clone()
		expect(copy.PrimaryPart).toBe(copy:FindFirstChildOfClass("Part"))
		expect(copy.PrimaryPart).never.toBe(part)
	end)

	test("models have a real pivot and size", function()
		local model = Instance.new("Model")
		local left, right = Instance.new("Part"), Instance.new("Part")
		left.Size, right.Size = Vector3.new(2, 2, 2), Vector3.new(2, 4, 2)
		left.Position, right.Position = Vector3.new(-5, 0, 0), Vector3.new(5, 0, 0)
		left.Parent, right.Parent = model, model
		expect(model:GetExtentsSize()).toBe(Vector3.new(12, 4, 2))
		expect(model:GetPivot().Position).toBe(Vector3.zero)
		model:PivotTo(CFrame.new(0, 10, 0))
		expect(right.Position).toBe(Vector3.new(5, 10, 0))
		model.PrimaryPart = right
		expect(model:GetPivot()).toBe(right.CFrame)
	end)

	test("attributes accept only what Roblox saves", function()
		local folder = Instance.new("Folder")
		folder:SetAttribute("Spawn", Vector3.one)
		expect(folder:GetAttribute("Spawn")).toBe(Vector3.one)
		expect(function()
			folder:SetAttribute("Items", {} :: any)
		end).toThrow("table is not a supported attribute type")
		expect(function()
			folder:SetAttribute("no spaces", 1)
		end).toThrow("is not a valid attribute name")
	end)

	test("tags count only inside the game", function()
		local CollectionService = game:GetService("CollectionService")
		local part = Instance.new("Part")
		part:AddTag("Lava")
		expect(#CollectionService:GetTagged("Lava")).toBe(0)
		part.Parent = workspace
		expect(CollectionService:GetTagged("Lava")).toEqual({ part })
		part:Destroy()
	end)

	test("tables cross a remote as copies", function()
		local event = Instance.new("BindableEvent")
		local received: any = nil
		event.Event:Connect(function(data)
			received = data
		end)
		local sent = setmetatable({ list = { 1, 2 }, at = Vector3.one }, { __index = { hidden = true } })
		event:Fire(sent)
		expect(received).never.toBe(sent)
		expect(received.list).toEqual({ 1, 2 })
		expect(received.at).toBe(Vector3.one)
		expect(getmetatable(received)).toBeNil()
	end)
end)

describe("everyday mistakes", function()
	local any: any = nil

	test("a name can be a number, but not nil", function()
		local folder = Instance.new("Folder")
		local child = Instance.new("Folder")
		child.Name = "12"
		child.Parent = folder
		expect(folder:FindFirstChild(12 :: any)).toBe(child)
		expect(folder:WaitForChild(12 :: any)).toBe(child)
		for _, method in { "FindFirstChild", "WaitForChild", "FindFirstChildOfClass", "IsA", "GetAttribute", "HasTag" } do
			expect(function()
				(folder :: any)[method](folder, nil)
			end).toThrow("Argument 1 missing or nil")
		end
		expect(function()
			game:GetService(any)
		end).toThrow("Argument 1 missing or nil")
		expect(function()
			folder.Name = any
		end).toThrow("string expected, got nil")
	end)

	test("an instance cannot be inside itself", function()
		local outer, inner = Instance.new("Folder"), Instance.new("Model")
		inner.Parent = outer
		expect(function()
			outer.Parent = outer
		end).toThrow("Attempt to set Folder as its own parent")
		expect(function()
			outer.Parent = inner
		end).toThrow("Attempt to set parent of Folder to Folder.Model would result in circular reference")
		expect(function()
			outer.Parent = 5 :: any
		end).toThrow("Instance expected, got number")
		expect(outer.Parent).toBeNil()
	end)

	test("classes that are no services, and classes that cannot be created", function()
		expect(function()
			game:GetService("Part" :: any)
		end).toThrow("'Part' is not a valid Service name")
		expect(function()
			Instance.new("BasePart" :: any)
		end).toThrow('Unable to create an Instance of type "BasePart"')
		expect(game:FindService("Players")).toBe(game.Players)
		expect(function()
			(Instance.new("Part") :: any).ClassName = "Wedge"
		end).toThrow("Property is read only")
	end)

	test("whole numbers are rounded, a half away from zero", function()
		local value = Instance.new("IntValue")
		for given, kept in { [1.4] = 1, [1.5] = 2, [-1.5] = -2 } do
			value.Value = given
			expect(value.Value).toBe(kept)
		end
		expect(function()
			Instance.new("Part").Anchored = "yes" :: any
		end).toThrow("boolean expected, got string")
	end)

	test("old names still work", function()
		local folder: any = Instance.new("Folder")
		local part = Instance.new("Part", folder)
		expect(folder:findFirstChild("Part")).toBe(part)
		expect(folder:children()).toEqual({ part })
		expect(folder.className).toBe("Folder")
		local count = 0
		folder.childAdded:connect(function()
			count += 1
		end):disconnect()
		Instance.new("Part", folder)
		expect(count).toBe(0)
	end)

	test("properties go back to their default", function()
		local label = Instance.new("TextLabel")
		label.Rotation = 90
		expect(label:IsPropertyModified("Rotation")).toBe(true)
		label:ResetPropertyToDefault("Rotation")
		expect(label.Rotation).toBe(0)
		expect(label:IsPropertyModified("Rotation")).toBe(false)
	end)
end)

test("QueryDescendants reads selectors", function()
	local root = Instance.new("Folder")
	local function add(className: any, name: string, parent: Instance, tag: string?)
		local inst: any = Instance.new(className)
		inst.Name = name
		inst.Parent = parent
		if tag then
			inst:AddTag(tag)
		end
		return inst
	end
	local sword = add("Model", "Sword", root, "Weapon")
	local handle = add("Part", "Handle", sword)
	local blade = add("MeshPart", "Blade", sword, "Sharp")
	local gem = add("Part", "Gem", blade)
	local crate = add("Part", "Crate", root)
	handle.Position, blade.Position = Vector3.zero, Vector3.new(0, 3, 0)
	gem.Position, crate.Position = Vector3.new(0, 4, 0), Vector3.new(50, 0, 0)
	crate.Anchored = true
	crate:SetAttribute("Fuel", 75)
	crate:SetAttribute("Kind", "Old Wood")

	for selector, found in
		{
			["BasePart"] = { handle, blade, gem, crate },
			[".Weapon"] = { sword },
			["#Handle"] = { handle },
			["Model.Weapon#Sword"] = { sword },
			["[Anchored = true]"] = { crate },
			["Part[Anchored=false]"] = { handle, gem },
			["[$Fuel]"] = { crate },
			["[$Fuel = 75]"] = { crate },
			["[$Fuel = 76]"] = {},
			['[$Kind = "Old Wood"]'] = { crate },
			["Model > Part"] = { handle },
			["Model >> Part"] = { handle, gem },
			["> Part"] = { crate },
			["Model > MeshPart > Part"] = { gem },
			["MeshPart, #Crate"] = { blade, crate },
			[":not(BasePart)"] = { sword },
			["Part:not([$Fuel], #Gem)"] = { handle },
			[":has(> .Sharp)"] = { sword },
			["Part:in-radius(5, #Handle)"] = { handle, gem },
		}
	do
		expect(root:QueryDescendants(selector)).toEqual(found)
	end
	expect(function()
		root:QueryDescendants("Part >")
	end).toThrow("cannot read the selector")
end)

test("a mock works wherever Roblox wants a function", function()
	local handler = mock.fn()
	task.spawn(handler, 1)
	task.delay(1, handler, 2)
	local event = Instance.new("BindableEvent")
	event.Event:Connect(handler)
	event.Event:Once(handler)
	event:Fire(3)
	task.wait(1)
	expect(handler).toHaveBeenCalledTimes(4)
	expect(function()
		task.spawn({} :: any)
	end).toThrow("function or thread expected, got table")
	expect(function()
		event.Event:Connect(nil :: any)
	end).toThrow("Attempt to connect failed: Passed value is not a function")
end)
