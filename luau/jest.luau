-- Mocks, `expect.any(...)` and friends, and the `jest` object of Jest-Lua.
--
-- hooks: advance(seconds) and pendingWakes() for the clock, mockModule(module, factory),
-- resetModules() and requireActual(module) for `require`.
return function(hooks)
	local Jest = {}

	-- Plain functions that forward to a mock, as `jest.fn()` returns them.
	local mockOfFunction = setmetatable({}, { __mode = "k" })
	local allMocks = setmetatable({}, { __mode = "k" })

	function Jest.asMock(value)
		if type(value) == "table" and rawget(value, "_isMock") then
			return value
		end
		return mockOfFunction[value]
	end

	local function withoutCount(packed)
		return table.move(packed, 1, packed.n, 1, {})
	end

	function Jest.fn(defaultImpl)
		local queue = {}
		local impl = defaultImpl
		local returnsSelf = false
		local restore = nil
		local name = "jest.fn()"

		local spy = {
			_isMock = true,
			calls = {},
			results = {},
			_outcomes = {},
		}

		-- Methods work with `:` and, as in Jest-Lua, with `.`. All of them return the mock.
		local function method(methodName, fn)
			spy[methodName] = function(first, ...)
				if first == spy then
					fn(...)
				else
					fn(first, ...)
				end
				return spy
			end
		end
		local function clear()
			table.clear(spy.calls)
			table.clear(spy.results)
			table.clear(spy._outcomes)
		end
		local function reset()
			clear()
			table.clear(queue)
			impl = nil
			returnsSelf = false
		end
		local function constant(value)
			return function()
				return value
			end
		end
		method("mockReturnValue", function(value)
			impl = constant(value)
		end)
		method("mockReturnValueOnce", function(value)
			table.insert(queue, constant(value))
		end)
		method("mockImplementation", function(fn)
			impl = fn
		end)
		method("mockImplementationOnce", function(fn)
			table.insert(queue, fn)
		end)
		method("mockReturnThis", function()
			returnsSelf = true
		end)
		method("mockClear", clear)
		method("mockReset", reset)
		method("mockRestore", function()
			reset()
			if restore then
				restore()
			end
		end)
		method("mockName", function(newName)
			name = newName
		end)
		function spy.getMockName()
			return name
		end
		function spy._onRestore(fn)
			restore = fn
		end

		-- What Jest calls `mock.calls`, `mock.results` and `mock.lastCall`.
		spy.mock = setmetatable({}, {
			__index = function(_, key)
				if key == "calls" then
					local calls = {}
					for i, call in spy.calls do
						calls[i] = withoutCount(call)
					end
					return calls
				elseif key == "lastCall" then
					local last = spy.calls[#spy.calls]
					return if last then withoutCount(last) else nil
				elseif key == "results" then
					return spy._outcomes
				end
				return nil
			end,
		})

		allMocks[spy] = true
		return setmetatable(spy, {
			__tostring = function()
				return "[mock " .. name .. "]"
			end,
			__call = function(self, ...)
				table.insert(self.calls, table.pack(...))
				local outcome = { type = "incomplete" }
				table.insert(self._outcomes, outcome)
				local run = table.remove(queue, 1) or impl
				if run == nil then
					outcome.type = "return"
					outcome.value = if returnsSelf then (...) else nil
					return outcome.value
				end
				local result = table.pack(pcall(run, ...))
				if not result[1] then
					outcome.type = "throw"
					outcome.value = result[2]
					error(result[2], 0)
				end
				outcome.type = "return"
				outcome.value = result[2]
				table.insert(self.results, result[2])
				return table.unpack(result, 2, result.n)
			end,
		})
	end

	-- Values that compare by a rule instead of by content.
	local AsymmetricMT = {
		__tostring = function(self)
			return self._text
		end,
	}
	local function asymmetric(text, matches)
		return setmetatable({ _text = text, _matches = matches }, AsymmetricMT)
	end
	function Jest.isAsymmetric(value)
		return type(value) == "table" and getmetatable(value) == AsymmetricMT
	end

	local function isInstanceOf(value, class)
		local meta = if type(value) == "table" then getmetatable(value) else nil
		while type(meta) == "table" do
			if meta == class or rawget(meta, "__index") == class then
				return true
			end
			local index = rawget(meta, "__index")
			meta = if type(index) == "table" and index ~= meta then getmetatable(index) else getmetatable(meta)
		end
		return false
	end
	Jest.isInstanceOf = isInstanceOf

	-- `equals` is the deep comparison of `toEqual`; `describe` writes a value for messages.
	function Jest.asymmetricMatchers(equals, describe)
		local function containsPairs(value, expected)
			if type(value) ~= "table" then
				return false
			end
			for key, wanted in expected do
				if not equals(value[key], wanted) then
					return false
				end
			end
			return true
		end
		local function containsItems(value, expected)
			if type(value) ~= "table" then
				return false
			end
			for _, wanted in expected do
				local found = false
				for _, item in value do
					if equals(item, wanted) then
						found = true
						break
					end
				end
				if not found then
					return false
				end
			end
			return true
		end
		local function build(prefix, inverted)
			local function create(name, detail, matches)
				return asymmetric(prefix .. name .. "<" .. detail .. ">", function(value)
					return (if matches(value) then true else false) ~= inverted
				end)
			end
			return {
				objectContaining = function(expected)
					return create("ObjectContaining", describe(expected), function(value)
						return containsPairs(value, expected)
					end)
				end,
				arrayContaining = function(expected)
					return create("ArrayContaining", describe(expected), function(value)
						return containsItems(value, expected)
					end)
				end,
				stringContaining = function(expected)
					return create("StringContaining", expected, function(value)
						return type(value) == "string" and string.find(value, expected, 1, true) ~= nil
					end)
				end,
				stringMatching = function(pattern)
					return create("StringMatching", tostring(pattern), function(value)
						return type(value) == "string" and string.find(value, pattern) ~= nil
					end)
				end,
			}
		end
		local matchers = build("", false)
		matchers.never = build("Not", true)
		function matchers.any(kind)
			return asymmetric("Any<" .. tostring(kind) .. ">", function(value)
				return if type(kind) == "table"
					then isInstanceOf(value, kind)
					else hooks.typeof(value) == kind or type(value) == kind
			end)
		end
		function matchers.anything()
			return asymmetric("Anything", function(value)
				return value ~= nil
			end)
		end
		return matchers
	end

	local jest = {}
	Jest.jest = setmetatable(jest, {
		__index = function(_, key)
			error("rbxtest does not simulate jest." .. tostring(key), 2)
		end,
	})

	function jest.fn(implementation)
		local spy = Jest.fn(implementation)
		local function forward(...)
			return spy(...)
		end
		mockOfFunction[forward] = spy
		return spy, forward
	end
	function jest.isMockFunction(value)
		return Jest.asMock(value) ~= nil
	end
	function jest.spyOn(object, name)
		local original = object[name]
		local known = Jest.asMock(original)
		if known then
			return known
		elseif type(original) ~= "function" then
			error(string.format("Cannot spy the %s property because it is not a function", tostring(name)), 2)
		end
		local own = rawget(object, name)
		local spy = Jest.fn(original)
		spy._isSpy = true
		spy._onRestore(function()
			object[name] = own
		end)
		object[name] = spy
		return spy
	end
	for name, methodName in
		{ clearAllMocks = "mockClear", resetAllMocks = "mockReset", restoreAllMocks = "mockRestore" }
	do
		jest[name] = function()
			for spy in allMocks do
				-- Restoring is only for spies; a plain mock keeps its implementation.
				if name ~= "restoreAllMocks" or spy._isSpy then
					spy[methodName]()
				end
			end
			return jest
		end
	end

	-- Time is virtual in every rbxtest test, so fake and real timers are the same.
	for _, name in { "useFakeTimers", "useRealTimers", "setTimeout", "retryTimes" } do
		jest[name] = function()
			return jest
		end
	end
	function jest.advanceTimersByTime(milliseconds)
		hooks.advance(milliseconds / 1000)
	end
	function jest.advanceTimersToNextTimer(steps)
		for _ = 1, steps or 1 do
			local wakes = hooks.pendingWakes()
			if #wakes == 0 then
				return
			end
			hooks.advance(wakes[1])
		end
	end
	function jest.runOnlyPendingTimers()
		local wakes = hooks.pendingWakes()
		if #wakes > 0 then
			hooks.advance(wakes[#wakes])
		end
	end
	function jest.runAllTimers()
		for _ = 1, 100000 do
			if #hooks.pendingWakes() == 0 then
				return
			end
			jest.advanceTimersToNextTimer()
		end
		error("Aborting after running 100000 timers, assuming an infinite loop!", 2)
	end
	function jest.clearAllTimers()
		hooks.clearTimers()
	end
	function jest.getTimerCount()
		return #hooks.pendingWakes()
	end

	function jest.mock(module, factory)
		if type(factory) ~= "function" then
			error("jest.mock needs a function that returns the module: jest.mock(module, function() return {} end)", 2)
		end
		hooks.mockModule(module, factory)
		return jest
	end
	jest.doMock = jest.mock
	jest.setMock = function(module, value)
		return jest.mock(module, function()
			return value
		end)
	end
	function jest.unmock(module)
		hooks.mockModule(module, nil)
		return jest
	end
	jest.dontMock = jest.unmock
	function jest.resetModules()
		hooks.resetModules()
		return jest
	end
	function jest.isolateModules(fn)
		hooks.resetModules()
		fn()
		hooks.resetModules()
	end
	jest.requireActual = hooks.requireActual

	return Jest
end
