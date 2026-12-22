describe("Vector3", function()
	test("is Luau's own vector type", function()
		local v = Vector3.new(1, -2.5, 3)
		expect(typeof(v)).toBe("Vector3")
		expect(type(v)).toBe("vector")
		expect(vector.create(1, -2.5, 3)).toBe(v)
		local byPosition = { [Vector3.new(1, 2, 3)] = "found" }
		expect(byPosition[Vector3.new(1, 2, 3)]).toBe("found")
		-- 32-bit parts, as in Roblox
		expect(Vector3.new(0.1, 0, 0).X == 0.1).toBe(false)
		expect(tostring(Vector3.new(0.1, 2, 3))).toBe("0.100000001, 2, 3")
	end)

	test("has every operator and method", function()
		local v = Vector3.new(1, -2.5, 3)
		expect(v:Abs()).toBe(Vector3.new(1, 2.5, 3))
		expect(v:Floor()).toBe(Vector3.new(1, -3, 3))
		expect(v:Ceil()).toBe(Vector3.new(1, -2, 3))
		expect(v:Sign()).toBe(Vector3.new(1, -1, 1))
		expect(v:Max(Vector3.zero)).toBe(Vector3.new(1, 0, 3))
		expect(v:Min(Vector3.zero)).toBe(Vector3.new(0, -2.5, 0))
		expect(v // 2).toBe(Vector3.new(0, -2, 1))
		expect(1 / Vector3.new(1, 2, 4)).toBe(Vector3.new(1, 0.5, 0.25))
		expect(Vector3.xAxis:Angle(Vector3.yAxis)).toBeCloseTo(math.pi / 2, 5)
		expect(Vector3.new(3, 4, 0).magnitude).toBe(5)
		expect(Vector3.FromNormalId(Enum.NormalId.Front)).toBe(Vector3.new(0, 0, -1))
		local unit = Vector3.zero.Unit
		expect(unit.X ~= unit.X).toBe(true)
	end)

	test("rejects what Roblox rejects", function()
		expect(function()
			local v: any = Vector3.one
			v.X = 5
		end).toThrow("X cannot be assigned to")
		expect(function()
			return (Vector3.one :: any).Foo
		end).toThrow("Foo is not a valid member of Vector3")
		expect(function()
			return Vector3.one + (1 :: any)
		end).toThrow("arithmetic (add)")
	end)
end)

describe("CFrame", function()
	test("round trips through every rotation order", function()
		local random = Random.new(7)
		for _, order in Enum.RotationOrder:GetEnumItems() do
			for _ = 1, 20 do
				local x, y, z = random:NextNumber(-1.5, 1.5), random:NextNumber(-1.5, 1.5), random:NextNumber(-1.5, 1.5)
				local cf = CFrame.fromEulerAngles(x, y, z, order)
				local a, b, c = cf:ToEulerAngles(order)
				expect(math.abs(a - x) + math.abs(b - y) + math.abs(c - z)).toBeLessThan(1e-4)
				local axis, angle = cf:ToAxisAngle()
				expect(CFrame.fromAxisAngle(axis, angle):FuzzyEq(cf, 1e-5)).toBe(true)
			end
		end
	end)

	test("converts between spaces", function()
		local cf = CFrame.new(10, 20, 30) * CFrame.Angles(0.1, 0.2, 0.3)
		local point = Vector3.new(1, 2, 3)
		expect(cf:PointToObjectSpace(cf * point):FuzzyEq(point, 1e-4)).toBe(true)
		expect((cf * cf:Inverse()):FuzzyEq(CFrame.identity, 1e-4)).toBe(true)
		expect(select("#", cf:PointToWorldSpace(point, point, point))).toBe(3)
		expect(cf:Lerp(CFrame.identity, 1):FuzzyEq(CFrame.identity, 1e-4)).toBe(true)
		expect(cf:Orthonormalize():FuzzyEq(cf, 1e-5)).toBe(true)
		expect(cf:inverse()).toBe(cf:Inverse())
		expect(CFrame.new(1, 2, 3, 0, 0, 0, 1)).toBe(CFrame.new(1, 2, 3))
	end)

	test("turns one vector into another", function()
		for _, to in { Vector3.yAxis, Vector3.xAxis, -Vector3.xAxis, Vector3.new(1, 2, 3).Unit } do
			local turned = CFrame.fromRotationBetweenVectors(Vector3.xAxis, to) * Vector3.xAxis
			expect(turned:FuzzyEq(to, 1e-4)).toBe(true)
		end
	end)

	test("prints and fails like Roblox", function()
		expect(tostring(CFrame.new(1, 2, 3))).toBe("1, 2, 3, 1, 0, 0, 0, 1, 0, 0, 0, 1")
		expect(type(CFrame.new())).toBe("userdata")
		expect(function()
			return CFrame.new() * (2 :: any)
		end).toThrow("arithmetic (mul) on CFrame and number")
	end)
end)

describe("other types", function()
	test("compare by value and print like Roblox", function()
		expect(UDim2.new(1, 2, 3, 4) + UDim2.new(1, 1, 1, 1)).toBe(UDim2.new(2, 3, 4, 5))
		expect(tostring(UDim2.new(1, 2, 3, 4))).toBe("{1, 2}, {3, 4}")
		expect(-Vector2.new(3, -4)).toBe(Vector2.new(-3, 4))
		expect(NumberRange.new(1, 2)).toBe(NumberRange.new(1, 2))
		expect(NumberSequence.new(1, 0)).toBe(NumberSequence.new(1, 0))
		expect(ColorSequence.new(Color3.new(1, 0, 0))).toBe(ColorSequence.new(Color3.new(1, 0, 0)))
		expect(Rect.new(0, 0, 3, 1).Width).toBe(3)
		expect(TweenInfo.new()).toBe(TweenInfo.new(1, Enum.EasingStyle.Quad, Enum.EasingDirection.Out))
		expect(PhysicalProperties.new(Enum.Material.Ice).Density).toBeCloseTo(0.919, 5)
		expect(Font.fromEnum(Enum.Font.GothamBold)).toBe(
			Font.new("rbxasset://fonts/families/GothamSSm.json", Enum.FontWeight.Bold)
		)
	end)

	test("colors", function()
		local h, s, v = Color3.fromHSV(0.25, 0.5, 0.75):ToHSV()
		expect(h).toBeCloseTo(0.25, 5)
		expect(s).toBeCloseTo(0.5, 5)
		expect(v).toBeCloseTo(0.75, 5)
		expect(Color3.fromHex("#fff")).toBe(Color3.new(1, 1, 1))
		expect(function()
			Color3.fromHex("nothex")
		end).toThrow("Unable to convert characters to hex value")
		expect(BrickColor.new(Color3.fromRGB(196, 40, 28)).Name).toBe("Bright red")
		expect(BrickColor.new("no such color").Name).toBe("Medium stone grey")
	end)

	test("Random gives the numbers of math.random", function()
		for _, seed in { 0, 1, 42, 2147483647 } do
			math.randomseed(seed)
			local random = Random.new(seed)
			for _ = 1, 50 do
				expect(random:NextNumber()).toBe(math.random())
				expect(random:NextInteger(-1000000, 1000000)).toBe(math.random(-1000000, 1000000))
			end
		end
	end)

	test("DateTime reads and writes text", function()
		local date = DateTime.fromUniversalTime(2026, 12, 22, 15, 4, 5, 67)
		expect(date:FormatUniversalTime("dddd, MMMM Do YYYY, h:mm:ss a [at] SSS", "en-us")).toBe(
			"Tuesday, December 22nd 2026, 3:04:05 pm at 067"
		)
		expect(DateTime.fromIsoDate("2026-12-22T15:04:05.5+03:00").UnixTimestampMillis).toBe(1797941045500)
		expect(DateTime.fromIsoDate("2026-13-01")).toBeNil()
	end)

	test("enums know their items", function()
		expect(Enum.Material:FromName("Ice")).toBe(Enum.Material.Ice)
		expect(Enum.Material:FromValue(1536)).toBe(Enum.Material.Ice)
		expect(tostring(Enum.Material.Ice)).toBe("Enum.Material.Ice")
		expect(Enum.RaycastFilterType.Blacklist).toBe(Enum.RaycastFilterType.Exclude)
		expect(function()
			return (Enum.Material :: any).Chocolate
		end).toThrow('Chocolate is not a valid member of "Enum.Material"')
	end)

	test("utf8 and SharedTable", function()
		local ends = {}
		for _, last in utf8.graphemes("a👨‍👩‍👧é") do
			table.insert(ends, last)
		end
		expect(ends).toEqual({ 1, 19, 21 })
		expect(#utf8.nfdnormalize("é")).toBe(3)
		local shared = SharedTable.new({ coins = 1 })
		expect(SharedTable.increment(shared, "coins", 5)).toBe(1)
		expect(shared.coins).toBe(6)
		expect(typeof(shared)).toBe("SharedTable")
	end)
end)
