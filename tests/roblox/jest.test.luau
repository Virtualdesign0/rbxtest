-- Written for Jest-Lua. The package is not installed here; rbxtest brings the functions itself.
local JestGlobals = require("@DevPackages/JestGlobals")
local describe, it, expect, jest = JestGlobals.describe, JestGlobals.it, JestGlobals.expect, JestGlobals.jest

describe("matchers", function()
	it("compare by rules", function()
		expect({ id = 5, name = "Ada", tags = { "a", "b" } }).toEqual({
			id = expect.any("number"),
			name = expect.stringContaining("d"),
			tags = expect.arrayContaining({ "b" }),
		})
		expect({ a = 1, b = { c = 2, d = 3 } }).toMatchObject({ b = { c = 2 } })
		expect({ a = 1 }).toEqual(expect.never.objectContaining({ a = 2 }))
		expect({ { x = 1 } }).toContainEqual({ x = 1 })
		expect({ a = { b = { 10, 20 } } }).toHaveProperty("a.b[2]", 20)
		expect({ a = 1 }).never.toHaveProperty("b")
		expect(0 / 0).toBeNaN()
		expect(nil).toBeUndefined()
	end)

	it("tell objects of a class from plain tables only when asked", function()
		local Class = {}
		Class.__index = Class
		local object = setmetatable({ x = 1 }, Class)
		expect(object).toEqual({ x = 1 })
		expect(object).never.toStrictEqual({ x = 1 })
		expect(object).toBeInstanceOf(Class)
		expect(object).toEqual(expect.any(Class))
	end)

	it("can be added", function()
		expect.extend({
			toBeDivisibleBy = function(_context, received, argument)
				return {
					pass = received % argument == 0,
					message = function()
						return received .. " is not divisible by " .. argument
					end,
				}
			end,
		})
		expect(10).toBeDivisibleBy(5)
		expect(function()
			expect(10).toBeDivisibleBy(3)
		end).toThrow("10 is not divisible by 3")
	end)
end)

describe("mocks", function()
	it("record calls and results", function()
		local mock, mockFn = jest.fn(function(a, b)
			return a + b
		end)
		mock.mockReturnValueOnce(100)
		expect(mockFn(1, 2)).toBe(100)
		expect(mockFn(3, 4)).toBe(7)
		expect(mock.mock.calls).toEqual({ { 1, 2 }, { 3, 4 } })
		expect(mock.mock.results[2]).toEqual({ type = "return", value = 7 })
		expect(mockFn).toHaveBeenLastCalledWith(3, 4)
		expect(mockFn).toHaveBeenNthCalledWith(1, 1, expect.any("number"))
		expect(mockFn).toHaveReturnedWith(7)
	end)

	it("spy on methods and put them back", function()
		local shop = {
			buy = function(_, item)
				return "bought " .. item
			end,
		}
		local original = shop.buy
		local spy = jest.spyOn(shop, "buy")
		expect(shop:buy("sword")).toBe("bought sword")
		expect(spy).toHaveBeenCalledWith(shop, "sword")
		spy.mockReturnValue("sold out")
		expect(shop:buy("sword")).toBe("sold out")
		jest.restoreAllMocks()
		expect(shop.buy).toBe(original)
	end)
end)

describe("time", function()
	it("moves by hand", function()
		jest.useFakeTimers()
		local callback = jest.fn()
		task.delay(10, callback)
		task.delay(20, callback)
		jest.advanceTimersByTime(9999)
		expect(callback).never.toHaveBeenCalled()
		jest.advanceTimersByTime(1)
		expect(callback).toHaveBeenCalledTimes(1)
		expect(jest.getTimerCount()).toBe(1)
		jest.runAllTimers()
		expect(callback).toHaveBeenCalledTimes(2)
	end)

	it("waits for done", function(done)
		task.delay(1, done)
	end)

	it("waits for a promise", function()
		local promise = {}
		function promise:andThen(resolve)
			task.delay(1, resolve)
		end
		return promise
	end)
end)

describe("tables of cases", function()
	local seen = {}
	it.each({ { 1, 2, 3 }, { 2, 3, 5 } })("%d + %d = %d", function(a, b, sum)
		table.insert(seen, a)
		expect(a + b).toBe(sum)
	end)
	it.each({ { word = "a", length = 1 }, { word = "abc", length = 3 } })("$word has $length", function(case)
		expect(#case.word).toBe(case.length)
	end)
	it("ran them all", function()
		expect(seen).toEqual({ 1, 2 })
	end)
	it.failing("knows a test that should fail", function()
		expect(1).toBe(2)
	end)
	it.todo("is written later")
end)
