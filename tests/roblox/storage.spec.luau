local HttpService = game:GetService("HttpService")

describe("data stores in normal tests", function()
	local store
	beforeEach(function()
		sandbox.reset()
		store = game:GetService("DataStoreService"):GetDataStore("Players")
	end)

	test("keep tables the way Roblox does", function()
		store:SetAsync("mixed", { 1, 2, name = "lost" } :: any)
		expect(store:GetAsync("mixed")).toEqual({ 1, 2 })
		store:SetAsync("sparse", { [10] = "ten", [20] = { [3] = 1 } })
		expect(store:GetAsync("sparse")).toEqual({ ["10"] = "ten", ["20"] = { ["3"] = 1 } })
		store:SetAsync("bytes", buffer.fromstring("hey"))
		expect(buffer.tostring(store:GetAsync("bytes"))).toBe("hey")
	end)

	test("refuse what Roblox refuses", function()
		for text, value in
			{
				["value.at is a Vector3"] = { at = Vector3.one },
				["value.part is a Instance"] = { part = workspace },
				["value.run is a function"] = { run = print },
				["value is not valid UTF-8 text"] = "\255",
			} :: { [string]: any }
		do
			expect(function()
				store:SetAsync("key", value)
			end).toThrow(text)
		end
		expect(function()
			store:SetAsync(string.rep("k", 51), 1)
		end).toThrow("50 character limit")
	end)

	test("hand out copies", function()
		local data = { coins = 1 }
		store:SetAsync("key", data)
		data.coins = 99
		store:GetAsync("key").coins = 50
		expect(store:GetAsync("key")).toEqual({ coins = 1 })
	end)

	test("give metadata and versions back", function()
		local options = Instance.new("DataStoreSetOptions")
		options:SetMetadata({ source = "test" })
		store:SetAsync("key", 1, { 123 }, options)
		local _, info = store:GetAsync("key")
		expect(info:GetMetadata()).toEqual({ source = "test" })
		expect(info:GetUserIds()).toEqual({ 123 })
	end)
end)

describe("HttpService", function()
	test("writes JSON like Roblox", function()
		expect(HttpService:JSONEncode({})).toBe("[]")
		expect(HttpService:JSONEncode({ 1, 2, x = 3 } :: any)).toBe("[1,2]")
		expect(HttpService:JSONEncode({ at = Vector3.one, n = 1.5 })).toBe('{"at":null,"n":1.5}')
		local cyclic: any = {}
		cyclic.self = cyclic
		expect(function()
			HttpService:JSONEncode(cyclic)
		end).toThrow("tables cannot be cyclic")
	end)

	test("reads null as nil", function()
		local data = HttpService:JSONDecode('{"error":null,"list":[1,null,3]}')
		expect(data.error).toBeNil()
		expect(data.list[2]).toBeNil()
		expect(data.list[3]).toBe(3)
		local ok, message = pcall(HttpService.JSONDecode, HttpService, "{bad")
		expect(ok).toBe(false)
		expect(message).toBe("Can't parse JSON")
	end)

	test("keeps infinity and buffers over a round trip", function()
		local copy = HttpService:JSONDecode(HttpService:JSONEncode({ big = math.huge, bytes = buffer.fromstring("yo") }))
		expect(copy.big).toBe(math.huge)
		expect(buffer.tostring(copy.bytes)).toBe("yo")
	end)

	test("escapes everything except letters and digits", function()
		expect(HttpService:UrlEncode("https://www.roblox.com/discover#/")).toBe(
			"https%3A%2F%2Fwww%2Eroblox%2Ecom%2Fdiscover%23%2F"
		)
	end)
end)

test("memory stores share the rules", function()
	local map = game:GetService("MemoryStoreService"):GetSortedMap("Scores")
	map:SetAsync("a", { [5] = "x" }, 60)
	expect(map:GetAsync("a")).toEqual({ ["5"] = "x" })
	expect(function()
		map:SetAsync(string.rep("k", 129), 1, 60)
	end).toThrow("1 to 128 characters")
end)
