return function(host, opts)
	opts = opts or {}
	local specPath = opts.specPath or ""
	local updateSnapshots = opts.updateSnapshots == true
	local isCi = opts.isCi == true
	local Jest = opts.jest
	-- The `typeof` of the sandbox: it knows the Roblox types.
	local typeof = opts.typeof

	local function formatValue(val, depth)
		depth = depth or 0
		local t = type(val)
		if t == "string" then
			return string.format("%q", val)
		elseif t ~= "table" then
			return tostring(val)
		end
		if depth >= 3 then
			return "{...}"
		end
		local mt = getmetatable(val)
		if mt and (mt.__tostring or rawget(mt, "__rbxtype")) then
			return tostring(val)
		end
		local parts = {}
		local count = 0
		for k, v in pairs(val) do
			count += 1
			if count > 12 then
				table.insert(parts, "...")
				break
			end
			table.insert(parts, tostring(k) .. " = " .. formatValue(v, depth + 1))
		end
		return "{ " .. table.concat(parts, ", ") .. " }"
	end

	local function isPureArray(tbl)
		local n = #tbl
		local count = 0
		for k in pairs(tbl) do
			if type(k) ~= "number" or k < 1 or k > n or math.floor(k) ~= k then
				return false
			end
			count += 1
		end
		return count == n
	end

	local function isIdentifier(s)
		return type(s) == "string" and string.match(s, "^[%a_][%w_]*$") ~= nil
	end

	local function prettySerialize(val, level, seen)
		level = level or 0
		seen = seen or {}
		local t = type(val)
		if t == "nil" then
			return "nil"
		elseif t == "boolean" then
			return tostring(val)
		elseif t == "number" then
			if val ~= val then
				return "nan"
			end
			return string.format("%.14g", val)
		elseif t == "string" then
			return string.format("%q", val)
		elseif t == "vector" then
			return string.format("Vector3.new(%.6g, %.6g, %.6g)", val.x, val.y, val.z)
		elseif t ~= "table" then
			return "<" .. t .. ">"
		end

		local mt = getmetatable(val)
		local rbxType = mt and rawget(mt, "__rbxtype")
		if rbxType == "Vector2" then
			return string.format("Vector2.new(%.6g, %.6g)", val.X, val.Y)
		elseif rbxType == "Color3" then
			return string.format("Color3.fromRGB(%d, %d, %d)", math.floor(val.R * 255 + 0.5), math.floor(val.G * 255 + 0.5), math.floor(val.B * 255 + 0.5))
		elseif rbxType == "UDim" then
			return string.format("UDim.new(%.6g, %d)", val.Scale, val.Offset)
		elseif rbxType == "UDim2" then
			return string.format("UDim2.new(%.6g, %d, %.6g, %d)", val.X.Scale, val.X.Offset, val.Y.Scale, val.Y.Offset)
		elseif rbxType == "CFrame" then
			local x, y, z = val.X, val.Y, val.Z
			return string.format("CFrame.new(%.6g, %.6g, %.6g)", x, y, z)
		elseif rbxType == "EnumItem" then
			return tostring(val)
		elseif rbxType == "Instance" then
			local st = rawget(val, "_state")
			return string.format("Instance<%s %q>", st and st.className or "Instance", st and st.name or "")
		elseif mt and mt.__tostring then
			return tostring(val)
		end

		if seen[val] then
			return "<circular>"
		end
		if next(val) == nil then
			return "{}"
		end
		seen[val] = true

		local indent = string.rep("  ", level + 1)
		local closing = string.rep("  ", level)
		local lines = { "{" }

		if isPureArray(val) then
			for i = 1, #val do
				table.insert(lines, indent .. prettySerialize(val[i], level + 1, seen) .. ",")
			end
		else
			local keys = {}
			for k in pairs(val) do
				table.insert(keys, k)
			end
			table.sort(keys, function(a, b)
				local ta, tb = type(a), type(b)
				if ta ~= tb then
					return ta < tb
				end
				if ta == "number" or ta == "string" then
					return a < b
				end
				return tostring(a) < tostring(b)
			end)
			for i = 1, #keys do
				local k = keys[i]
				local kStr = if isIdentifier(k) then k else "[" .. prettySerialize(k, level + 1, seen) .. "]"
				table.insert(lines, indent .. kStr .. " = " .. prettySerialize(val[k], level + 1, seen) .. ",")
			end
		end

		seen[val] = nil
		table.insert(lines, closing .. "}")
		return table.concat(lines, "\n")
	end

	local function splitLines(s)
		local out = {}
		local start = 1
		while true do
			local nl = string.find(s, "\n", start, true)
			if not nl then
				table.insert(out, string.sub(s, start))
				break
			end
			table.insert(out, string.sub(s, start, nl - 1))
			start = nl + 1
		end
		return out
	end

	local function computeLineDiff(expectedStr, receivedStr, expectedLabel, receivedLabel)
		local expLines = splitLines(expectedStr)
		local recLines = splitLines(receivedStr)
		local out = {
			"- " .. (expectedLabel or "Expected"),
			"+ " .. (receivedLabel or "Received"),
		}

		local m, n = #expLines, #recLines
		if m <= 120 and n <= 120 then
			local dp = table.create(m + 1)
			for i = 1, m + 1 do
				dp[i] = table.create(n + 1, 0)
			end
			for i = m, 1, -1 do
				local row = dp[i]
				local nextRow = dp[i + 1]
				for j = n, 1, -1 do
					if expLines[i] == recLines[j] then
						row[j] = nextRow[j + 1] + 1
					else
						local a = nextRow[j]
						local b = row[j + 1]
						row[j] = if a >= b then a else b
					end
				end
			end

			local rawOps = {}
			local i, j = 1, 1
			while i <= m and j <= n do
				if expLines[i] == recLines[j] then
					table.insert(rawOps, { kind = " ", text = expLines[i] })
					i += 1
					j += 1
				elseif dp[i + 1][j] >= dp[i][j + 1] then
					table.insert(rawOps, { kind = "-", text = expLines[i] })
					i += 1
				else
					table.insert(rawOps, { kind = "+", text = recLines[j] })
					j += 1
				end
			end
			while i <= m do
				table.insert(rawOps, { kind = "-", text = expLines[i] })
				i += 1
			end
			while j <= n do
				table.insert(rawOps, { kind = "+", text = recLines[j] })
				j += 1
			end

			local keep = {}
			for idx = 1, #rawOps do
				if rawOps[idx].kind ~= " " then
					for c = math.max(1, idx - 2), math.min(#rawOps, idx + 2) do
						keep[c] = true
					end
				end
			end

			local lastPrinted = 0
			local emitted = 0
			for idx = 1, #rawOps do
				if keep[idx] then
					if lastPrinted > 0 and idx > lastPrinted + 1 then
						table.insert(out, "  ...")
					end
					table.insert(out, rawOps[idx].kind .. " " .. rawOps[idx].text)
					lastPrinted = idx
					emitted += 1
					if emitted >= 32 then
						table.insert(out, "  ... (diff truncated)")
						break
					end
				end
			end
		else
			local limit = math.min(math.max(m, n), 24)
			for idx = 1, limit do
				local el = expLines[idx]
				local rl = recLines[idx]
				if el == rl then
					table.insert(out, "  " .. (el or ""))
				else
					if el ~= nil then
						table.insert(out, "- " .. el)
					end
					if rl ~= nil then
						table.insert(out, "+ " .. rl)
					end
				end
			end
		end

		return table.concat(out, "\n")
	end

	local snapStore = nil
	local snapDirty = false
	local currentTestFullName = ""
	local snapshotCounters = {}

	local function parseSnapshotFile(raw)
		local parsed = {}
		if not raw or raw == "" then
			return parsed
		end
		local pos = 1
		local len = #raw
		while pos <= len do
			local prefixStart, prefixEnd = string.find(raw, 'exports["', pos, true)
			if not prefixStart then
				break
			end
			local i = prefixEnd + 1
			local keyChars = {}
			local foundEnd = false
			while i <= len do
				local ch = string.sub(raw, i, i)
				if ch == "\\" and i < len then
					table.insert(keyChars, string.sub(raw, i + 1, i + 1))
					i += 2
				elseif ch == '"' then
					foundEnd = true
					i += 1
					break
				else
					table.insert(keyChars, ch)
					i += 1
				end
			end
			if not foundEnd then
				break
			end
			local eqStart, headerEnd, eqs = string.find(raw, "^%]%s*=%s*%[(=*)%[\n", i)
			if not eqStart then
				pos = i
				continue
			end
			local closeMarker = "\n]" .. eqs .. "]"
			local closeStart, closeEnd = string.find(raw, closeMarker, headerEnd + 1, true)
			if not closeStart then
				break
			end
			local key = table.concat(keyChars)
			local body = string.sub(raw, headerEnd + 1, closeStart - 1)
			parsed[key] = body
			pos = closeEnd + 1
		end
		return parsed
	end

	local function serializeSnapshotFile(entries)
		local keys = {}
		for k in pairs(entries) do
			table.insert(keys, k)
		end
		table.sort(keys)
		local chunks = { "-- rbxtest Snapshot v1\n" }
		for i = 1, #keys do
			local k = keys[i]
			local body = entries[k]
			local escapedKey = string.gsub(k, "\\", "\\\\")
			escapedKey = string.gsub(escapedKey, '"', '\\"')
			local eqs = ""
			while string.find(body, "]" .. eqs .. "]", 1, true) ~= nil do
				eqs ..= "="
			end
			table.insert(
				chunks,
				string.format('exports["%s"] = [%s[\n%s\n]%s]\n', escapedKey, eqs, body, eqs)
			)
		end
		return table.concat(chunks, "\n")
	end

	local function ensureSnapshotStore()
		if snapStore ~= nil then
			return snapStore
		end
		local raw = if host.readSnapshot and specPath ~= "" then host.readSnapshot(specPath) else nil
		snapStore = parseSnapshotFile(raw)
		return snapStore
	end

	local function flushSnapshots()
		if snapDirty and snapStore and host.writeSnapshot and specPath ~= "" then
			host.writeSnapshot(specPath, serializeSnapshotFile(snapStore))
			snapDirty = false
		end
	end

	-- `strict` also wants the same metatables, as `toStrictEqual` does.
	local function deepEqual(a, b, path, seen, strict)
		if a == b then
			return true, nil
		end
		local rule = if Jest.isAsymmetric(b) then b elseif Jest.isAsymmetric(a) then a else nil
		if rule then
			if rule._matches(if rule == b then a else b) then
				return true, nil
			end
			return false, string.format("Mismatch at %s: expected %s, received %s", path or "root", formatValue(b), formatValue(a))
		end
		if type(a) == "number" and type(b) == "number" and a ~= a and b ~= b then
			return true, nil
		end
		if type(a) ~= "table" or type(b) ~= "table" then
			return false,
				string.format(
					"Mismatch at %s: expected %s, received %s",
					path or "root",
					formatValue(b),
					formatValue(a)
				)
		end
		-- Values of Roblox types are only equal by `==`; other objects compare by their fields.
		if typeof(a) ~= "table" or typeof(b) ~= "table" or (strict and getmetatable(a) ~= getmetatable(b)) then
			return false,
				string.format(
					"Mismatch at %s: expected %s, received %s",
					path or "root",
					formatValue(b),
					formatValue(a)
				)
		end
		seen = seen or {}
		local bucket = seen[a]
		if bucket then
			if bucket[b] then
				return true, nil
			end
		else
			bucket = {}
			seen[a] = bucket
		end
		bucket[b] = true
		local seenKeys = {}
		for k, bv in pairs(b) do
			seenKeys[k] = true
			local nextPath = (path or "root") .. "." .. tostring(k)
			local ok, diff = deepEqual(rawget(a, k), bv, nextPath, seen, strict)
			if not ok then
				return false, diff
			end
		end
		for k, av in pairs(a) do
			if not seenKeys[k] then
				local nextPath = (path or "root") .. "." .. tostring(k)
				return false,
					string.format("Unexpected key at %s: received %s", nextPath, formatValue(av))
			end
		end
		return true, nil
	end

	-- Like pcall, but an error in a thread or event handler that the function started counts too.
	local function tryCall(fn)
		local known = opts.countBackgroundErrors()
		local ok, err = pcall(fn)
		local background = opts.takeBackgroundError(known)
		if ok and background then
			return false, background
		end
		return ok, err
	end

	local CHAIN_WORDS = { to = true, be = true, been = true, have = true, was = true, at = true }
	local CHAIN_METHODS = { ok = true, a = true, an = true, equal = true, near = true, throw = true }
	local customMatchers = {}
	local createChain

	-- Jest-Lua gives matchers a first argument with helpers, TestEZ does not.
	local function matcherContext(inverted)
		return {
			isNot = inverted,
			promise = "",
			equals = function(a, b)
				return (deepEqual(a, b))
			end,
			utils = {
				stringify = formatValue,
				printReceived = formatValue,
				printExpected = formatValue,
				matcherHint = function(name)
					return "expect(received)." .. tostring(name) .. "(expected)"
				end,
			},
		}
	end

	-- Matchers added with `expect.extend`. An implementation returns `{ pass = boolean, message = string }`.
	local function extendedMatcher(owner, actual, inverted, name)
		local implementation = customMatchers[name]
		if implementation == nil then
			return nil
		end
		return function(...)
			local arguments = table.pack(...)
			local from = if arguments[1] == owner then 2 else 1
			local result = if implementation.isJest
				then implementation.run(matcherContext(inverted), actual, table.unpack(arguments, from, arguments.n))
				else implementation.run(actual, table.unpack(arguments, from, arguments.n))
			if (if result.pass then true else false) == inverted then
				local message = result.message or (name .. " failed")
				message = tostring(if type(message) == "function" then message() else message)
				if opts.onExpectationFailed then
					opts.onExpectationFailed(message)
				end
				error(message, 2)
			end
			return createChain(actual, false)
		end
	end

	-- `expect(x).to.never.be.ok()` and friends. Follows TestEZ, including calls with `:` and
	-- `never` anywhere in the chain; a finished assertion drops the `never`.
	-- `owner` is the table that methods called with `:` pass first when it is not the chain itself.
	function createChain(actual, inverted, owner)
		local chain = {}

		local function finish(pass, message)
			if (if pass then true else false) == inverted then
				if inverted then
					message = "Expected NOT: " .. message
				end
				if opts.onExpectationFailed then
					opts.onExpectationFailed(message)
				end
				error(message, 3)
			end
			return if inverted then createChain(actual, false) else chain
		end

		local function withoutSelf(first, ...)
			if first == chain or (owner ~= nil and first == owner) then
				return ...
			end
			return first, ...
		end

		function chain.ok()
			return finish(actual ~= nil, string.format("Expected %s to be non-nil (ok)", formatValue(actual)))
		end

		function chain.a(...)
			local expectedType = withoutSelf(...)
			local actualType = typeof(actual)
			return finish(
				actualType == expectedType or type(actual) == expectedType,
				string.format("Expected type %q, received %q", tostring(expectedType), actualType)
			)
		end
		chain.an = chain.a

		function chain.equal(...)
			local expected = withoutSelf(...)
			return finish(
				actual == expected,
				string.format("Expected %s, received %s", formatValue(expected), formatValue(actual))
			)
		end

		-- `limit` is the largest allowed difference.
		function chain.near(...)
			local expected, limit = withoutSelf(...)
			limit = limit or 1e-7
			return finish(
				type(actual) == "number" and math.abs(actual - expected) <= limit,
				string.format("Expected %s to be within %g of %s", formatValue(actual), limit, formatValue(expected))
			)
		end

		function chain.throw(...)
			local expectedSubstr = withoutSelf(...)
			local ok, err = tryCall(actual)
			if ok then
				return finish(false, "Expected function to throw, but it succeeded")
			end
			local text = tostring(err)
			if expectedSubstr == nil then
				return finish(true, "threw " .. text)
			end
			return finish(
				string.find(text, expectedSubstr, 1, true) ~= nil,
				string.format("Expected error matching %q, received %q", expectedSubstr, text)
			)
		end

		return setmetatable(chain, {
			__index = function(_, key)
				if CHAIN_WORDS[key] then
					return chain
				elseif key == "never" then
					return createChain(actual, not inverted)
				end
				return extendedMatcher(chain, actual, inverted, key)
			end,
		})
	end

	-- Other names that Jest has for the same matchers.
	local MATCHER_ALIASES = {
		toBeNull = "toBeNil",
		toBeUndefined = "toBeNil",
		toThrowError = "toThrow",
		toBeCalled = "toHaveBeenCalled",
		toBeCalledTimes = "toHaveBeenCalledTimes",
		toBeCalledWith = "toHaveBeenCalledWith",
		lastCalledWith = "toHaveBeenLastCalledWith",
		nthCalledWith = "toHaveBeenNthCalledWith",
		toReturn = "toHaveReturned",
		toReturnTimes = "toHaveReturnedTimes",
		toReturnWith = "toHaveReturnedWith",
		lastReturnedWith = "toHaveLastReturnedWith",
		nthReturnedWith = "toHaveNthReturnedWith",
	}

	local function formatArguments(packed)
		local parts = {}
		for i = 1, packed.n do
			parts[i] = formatValue(packed[i])
		end
		return "(" .. table.concat(parts, ", ") .. ")"
	end

	local function createExpect(actual, inverted)
		local function check(pass, msg)
			if (if pass then true else false) == inverted and opts.onExpectationFailed then
				opts.onExpectationFailed(msg)
			end
			if inverted then
				if pass then
					error("Expected NOT: " .. msg, 3)
				end
			else
				if not pass then
					error(msg, 3)
				end
			end
		end

		local matchers = {}

		function matchers.toBe(expected)
			check(
				actual == expected,
				string.format("Expected %s, received %s", formatValue(expected), formatValue(actual))
			)
		end

		function matchers.toEqual(expected)
			local ok, diff = deepEqual(actual, expected, "value")
			if not ok and not inverted then
				if type(actual) == "table" and type(expected) == "table"
					and getmetatable(actual) == nil and getmetatable(expected) == nil
				then
					local expStr = prettySerialize(expected)
					local recStr = prettySerialize(actual)
					if expStr ~= recStr then
						local visualDiff = computeLineDiff(expStr, recStr, "Expected", "Received")
						check(false, (diff or "Values are not equal") .. "\n" .. visualDiff)
						return
					end
				end
			end
			check(ok, diff or string.format("Expected %s to equal %s", formatValue(actual), formatValue(expected)))
		end

		function matchers.toMatchSnapshot(hint, methodCallHint)
			-- `expect(x):toMatchSnapshot("name")` passes the matchers table first.
			if hint == matchers then
				hint = methodCallHint
			end
			assert(not inverted, "expect(...).never.toMatchSnapshot() is not supported")
			local store = ensureSnapshotStore()
			local baseName = if currentTestFullName ~= "" then currentTestFullName else "snapshot"
			if hint and hint ~= "" then
				baseName = baseName .. ": " .. tostring(hint)
			end
			local count = (snapshotCounters[baseName] or 0) + 1
			snapshotCounters[baseName] = count
			local key = baseName .. " " .. tostring(count)
			local serialized = prettySerialize(actual)
			local existing = store[key]

			if existing == nil then
				if isCi and not updateSnapshots then
					check(false, string.format("Missing snapshot %q\nHint: run `rbxtest -u` locally and commit the .snap file", key))
					return
				end
				store[key] = serialized
				snapDirty = true
				return
			end

			if existing == serialized then
				return
			end

			if updateSnapshots then
				store[key] = serialized
				snapDirty = true
				return
			end

			local visualDiff = computeLineDiff(existing, serialized, "Snapshot", "Received")
			check(
				false,
				string.format("Snapshot mismatch (%s)\n%s\nHint: run `rbxtest -u` to update snapshots", key, visualDiff)
			)
		end

		function matchers.toBeNil()
			check(actual == nil, string.format("Expected nil, received %s", formatValue(actual)))
		end

		function matchers.toBeDefined()
			check(actual ~= nil, "Expected value to be defined, received nil")
		end

		function matchers.toBeTruthy()
			check(actual ~= nil and actual ~= false, string.format("Expected truthy value, received %s", formatValue(actual)))
		end

		function matchers.toBeFalsy()
			check(actual == nil or actual == false, string.format("Expected falsy value, received %s", formatValue(actual)))
		end

		function matchers.toBeTypeOf(expectedType)
			local actualType = typeof(actual)
			check(
				actualType == expectedType,
				string.format("Expected typeof %q, received %q", expectedType, actualType)
			)
		end

		function matchers.toBeGreaterThan(n)
			check(
				type(actual) == "number" and actual > n,
				string.format("Expected %s > %s", formatValue(actual), formatValue(n))
			)
		end

		function matchers.toBeGreaterThanOrEqual(n)
			check(
				type(actual) == "number" and actual >= n,
				string.format("Expected %s >= %s", formatValue(actual), formatValue(n))
			)
		end

		function matchers.toBeLessThan(n)
			check(
				type(actual) == "number" and actual < n,
				string.format("Expected %s < %s", formatValue(actual), formatValue(n))
			)
		end

		function matchers.toBeLessThanOrEqual(n)
			check(
				type(actual) == "number" and actual <= n,
				string.format("Expected %s <= %s", formatValue(actual), formatValue(n))
			)
		end

		function matchers.toBeCloseTo(expected, precision)
			local eps = 10 ^ -(precision or 4)
			check(
				type(actual) == "number" and math.abs(actual - expected) <= eps,
				string.format("Expected %s to be close to %s (±%g)", formatValue(actual), formatValue(expected), eps)
			)
		end

		function matchers.toContain(item)
			if type(actual) == "string" then
				check(
					string.find(actual, tostring(item), 1, true) ~= nil,
					string.format("Expected %q to contain %q", actual, tostring(item))
				)
				return
			end
			if type(actual) == "table" then
				for _, v in pairs(actual) do
					if v == item then
						check(true, "contained")
						return
					end
				end
			end
			check(false, string.format("Expected %s to contain %s", formatValue(actual), formatValue(item)))
		end

		function matchers.toMatch(pattern)
			check(
				type(actual) == "string" and string.match(actual, pattern) ~= nil,
				string.format("Expected %s to match pattern %q", formatValue(actual), tostring(pattern))
			)
		end

		function matchers.toHaveLength(expectedLen)
			local len = if type(actual) == "string" or type(actual) == "table" then #actual else -1
			check(
				len == expectedLen,
				string.format("Expected length %d, received %d", expectedLen, len)
			)
		end

		function matchers.toThrow(expectedSubstr)
			local meta = if type(actual) == "table" then getmetatable(actual) else nil
			assert(
				type(actual) == "function" or (type(meta) == "table" and meta.__call ~= nil),
				"expect(fn).toThrow requires a function"
			)
			local ok, err = tryCall(actual)
			if ok then
				check(false, "Expected function to throw, but it succeeded")
				return
			end
			if type(expectedSubstr) == "table" and not Jest.isAsymmetric(expectedSubstr) then
				-- An error object: its message counts.
				local wanted = expectedSubstr.message
				local message = if type(err) == "table" then err.message else err
				check(
					deepEqual(err, expectedSubstr)
						or (wanted ~= nil and string.find(tostring(message), tostring(wanted), 1, true) ~= nil),
					string.format("Expected error %s, received %s", formatValue(expectedSubstr), formatValue(err))
				)
			elseif expectedSubstr ~= nil then
				local errStr = tostring(if type(err) == "table" and err.message ~= nil then err.message else err)
				check(
					string.find(errStr, expectedSubstr, 1, true) ~= nil,
					string.format("Expected error matching %q, received %q", expectedSubstr, errStr)
				)
			else
				check(true, "threw " .. tostring(err))
			end
		end

		local function spyOf()
			return Jest.asMock(actual) or error("Expected a mock.fn() spy", 3)
		end
		local function isCallWith(call, expected)
			if call == nil or call.n ~= expected.n then
				return false
			end
			for i = 1, expected.n do
				if not deepEqual(call[i], expected[i]) then
					return false
				end
			end
			return true
		end
		local function describeCalls(calls)
			local lines = {}
			for i = 1, math.min(#calls, 5) do
				table.insert(lines, "\n  call " .. i .. ": " .. formatArguments(calls[i]))
			end
			if #calls > 5 then
				table.insert(lines, "\n  and " .. #calls - 5 .. " more")
			end
			return if #calls == 0 then " (it was never called)" else table.concat(lines)
		end

		function matchers.toHaveBeenCalled()
			check(#spyOf().calls > 0, "Expected mock function to have been called")
		end

		function matchers.toHaveBeenCalledTimes(expectedCount)
			local calls = spyOf().calls
			check(
				#calls == expectedCount,
				string.format("Expected mock to be called %d times, called %d times", expectedCount, #calls)
			)
		end

		function matchers.toHaveBeenCalledWith(...)
			local calls = spyOf().calls
			local expected = table.pack(...)
			local matched = false
			for _, call in calls do
				matched = matched or isCallWith(call, expected)
			end
			check(
				matched,
				"Expected mock function to have been called with matching arguments: "
					.. formatArguments(expected)
					.. describeCalls(calls)
			)
		end

		function matchers.toHaveBeenNthCalledWith(index, ...)
			local calls = spyOf().calls
			local expected = table.pack(...)
			check(
				isCallWith(calls[index], expected),
				string.format("Expected call %d to have the arguments %s%s", index, formatArguments(expected), describeCalls(calls))
			)
		end

		function matchers.toHaveBeenLastCalledWith(...)
			local calls = spyOf().calls
			local expected = table.pack(...)
			check(
				isCallWith(calls[#calls], expected),
				"Expected the last call to have the arguments " .. formatArguments(expected) .. describeCalls(calls)
			)
		end

		local function returned()
			local values = { n = 0 }
			for _, outcome in spyOf()._outcomes do
				if outcome.type == "return" then
					values.n += 1
					values[values.n] = outcome.value
				end
			end
			return values
		end
		function matchers.toHaveReturned()
			check(returned().n > 0, "Expected mock function to have returned")
		end
		function matchers.toHaveReturnedTimes(count)
			check(returned().n == count, string.format("Expected mock to return %d times, returned %d times", count, returned().n))
		end
		function matchers.toHaveReturnedWith(expected)
			local values = returned()
			local matched = false
			for i = 1, values.n do
				matched = matched or deepEqual(values[i], expected)
			end
			check(matched, string.format("Expected mock to return %s, returned %s", formatValue(expected), formatArguments(values)))
		end
		function matchers.toHaveLastReturnedWith(expected)
			local values = returned()
			check(
				values.n > 0 and deepEqual(values[values.n], expected),
				string.format("Expected mock to return %s last, returned %s", formatValue(expected), formatArguments(values))
			)
		end
		function matchers.toHaveNthReturnedWith(index, expected)
			local outcome = spyOf()._outcomes[index]
			check(
				outcome ~= nil and outcome.type == "return" and deepEqual(outcome.value, expected),
				string.format("Expected call %d to return %s, returned %s", index, formatValue(expected), formatValue(outcome and outcome.value))
			)
		end

		function matchers.toBeNaN()
			check(actual ~= actual, string.format("Expected NaN, received %s", formatValue(actual)))
		end

		function matchers.toStrictEqual(expected)
			local ok, diff = deepEqual(actual, expected, "value", nil, true)
			check(ok, diff or string.format("Expected %s to strictly equal %s", formatValue(actual), formatValue(expected)))
		end

		function matchers.toContainEqual(item)
			local found = false
			for _, value in if type(actual) == "table" then actual else {} do
				found = found or deepEqual(value, item)
			end
			check(found, string.format("Expected %s to contain %s", formatValue(actual), formatValue(item)))
		end

		local function matchesObject(value, expected, path)
			if typeof(expected) ~= "table" or Jest.isAsymmetric(expected) or type(value) ~= "table" then
				return deepEqual(value, expected, path)
			end
			for key, wanted in expected do
				local ok, diff = matchesObject(value[key], wanted, path .. "." .. tostring(key))
				if not ok then
					return false, diff
				end
			end
			return true, nil
		end
		function matchers.toMatchObject(expected)
			local ok, diff = matchesObject(actual, expected, "value")
			check(ok, diff or string.format("Expected %s to match %s", formatValue(actual), formatValue(expected)))
		end

		-- `path` is "a.b[1]" or a list of keys.
		function matchers.toHaveProperty(path, ...)
			local keys = path
			if type(path) ~= "table" then
				keys = {}
				for key in string.gmatch(tostring(path), "[^%.%[%]]+") do
					table.insert(keys, key)
				end
			end
			local value = actual
			for _, key in keys do
				local container = value
				local ok = pcall(function()
					value = container[key]
					if value == nil and tonumber(key) then
						value = container[tonumber(key)]
					end
				end)
				if not ok or value == nil then
					value = nil
					break
				end
			end
			local name = if type(path) == "table" then table.concat(path, ".") else tostring(path)
			if select("#", ...) == 0 then
				check(value ~= nil, string.format("Expected %s to have the property %q", formatValue(actual), name))
			else
				local ok, diff = deepEqual(value, (...), name)
				check(ok, diff or string.format("Expected the property %q to equal %s", name, formatValue((...))))
			end
		end

		function matchers.toBeInstanceOf(class)
			check(
				Jest.isInstanceOf(actual, class),
				string.format("Expected %s to be an instance of %s", formatValue(actual), formatValue(class))
			)
		end

		for alias, name in MATCHER_ALIASES do
			matchers[alias] = matchers[name]
		end

		if not inverted then
			matchers.never = createExpect(actual, true)
			matchers["not"] = matchers.never
		end

		-- TestEZ words such as `to`, `be` and `have`. Built only when a spec uses them.
		return setmetatable(matchers, {
			__index = function(_, key)
				if CHAIN_WORDS[key] then
					return createChain(actual, inverted)
				elseif CHAIN_METHODS[key] then
					return createChain(actual, inverted, matchers)[key]
				end
				return extendedMatcher(matchers, actual, inverted, key)
			end,
		})
	end

	local mock = { fn = Jest.fn }

	local function createSuite(name, parent)
		return {
			name = name,
			parent = parent,
			beforeAll = {},
			afterAll = {},
			beforeEach = {},
			afterEach = {},
			tests = {},
			children = {},
			skip = false,
			only = false,
			-- Passed to hooks and tests. Values set in an outer suite are visible in inner ones.
			context = setmetatable({}, { __index = if parent then parent.context else nil }),
		}
	end

	local rootSuite = createSuite("", nil)
	local currentSuite = rootSuite

	-- Helper modules can declare tests too, as they can with TestEZ, but a module does not see the
	-- globals of the spec. So hand them to every callback that comes from such a module.
	local sharedEnvironments = setmetatable({}, { __mode = "k" })
	local function shareGlobals(fn)
		if type(fn) ~= "function" or opts.specGlobals == nil then
			return
		end
		local ok, env = pcall(getfenv, fn)
		if not ok or type(env) ~= "table" or sharedEnvironments[env] or env.expect ~= nil then
			return
		end
		local shared = setmetatable({}, {
			__index = function(_, key)
				local value = env[key]
				if value ~= nil then
					return value
				end
				return opts.specGlobals(key)
			end,
			__newindex = env,
		})
		sharedEnvironments[shared] = true
		pcall(setfenv, fn, shared)
	end

	local function registerDescribe(name, fn, opts2)
		opts2 = opts2 or {}
		local suite = createSuite(name, currentSuite)
		suite.skip = opts2.skip == true
		suite.only = opts2.only == true
		table.insert(currentSuite.children, suite)
		local prev = currentSuite
		currentSuite = suite
		shareGlobals(fn)
		local ok, err = xpcall(fn, opts.withUserLine)
		currentSuite = prev
		if not ok then
			error(err, 0)
		end
	end

	-- Fills the placeholders of an `each` title: %s and %d for values, $name for fields.
	local function formatTitle(title, row, index)
		local position = 0
		local text = string.gsub(title, "%%([sdifjop#%%])", function(kind)
			if kind == "%" then
				return "%"
			elseif kind == "#" then
				return tostring(index)
			end
			position += 1
			local value = row[position]
			if kind == "s" and type(value) ~= "table" then
				return tostring(value)
			end
			return if kind == "i" then string.format("%d", value) else formatValue(value)
		end)
		return (string.gsub(text, "%$([%a_][%w_]*)", function(name)
			local value = if type(row[1]) == "table" then row[1][name] else nil
			return if value == nil then nil else formatValue(value)
		end))
	end

	-- `each({ { 1, 2 }, { 3, 4 } })("adds %d and %d", fn)`. A row that is not a list, such as
	-- `{ a = 1 }` or `5`, is the only argument.
	local function createEach(register)
		return function(rows)
			return function(title, fn)
				for index, row in rows do
					local isList = type(row) == "table" and getmetatable(row) == nil and (#row > 0 or next(row) == nil)
					local arguments = if isList then row else { row }
					register(formatTitle(title, arguments, index), function()
						return fn(table.unpack(arguments, 1, table.maxn(arguments)))
					end)
				end
			end
		end
	end
	local function callable(call, extra)
		extra = extra or {}
		extra.each = createEach(call)
		return setmetatable(extra, {
			__call = function(_, name, fn, options)
				call(name, fn, options)
			end,
		})
	end

	local function describeWith(options)
		return function(name, fn)
			registerDescribe(name, fn, options)
		end
	end
	local describe = callable(describeWith(nil), {
		skip = callable(describeWith({ skip = true })),
		only = callable(describeWith({ only = true })),
	})

	local function registerTest(name, fn, opts2)
		opts2 = opts2 or {}
		shareGlobals(fn)
		table.insert(currentSuite.tests, {
			name = name,
			fn = fn,
			skip = opts2.skip == true,
			only = opts2.only == true,
			guardsItself = opts2.guardsItself == true,
		})
	end

	local function makePropRng(seed)
		local state = bit32.band(math.floor(math.abs(tonumber(seed) or 0x5EED1234)), 0xFFFFFFFF)
		if state == 0 then
			state = 0x6D2B79F5
		end
		return function()
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			return state / 4294967296
		end
	end

	local arb = {}

	function arb.int(minVal, maxVal)
		local lo = math.floor(minVal or -1000)
		local hi = math.floor(maxVal or 1000)
		if lo > hi then
			lo, hi = hi, lo
		end
		return {
			_isArb = true,
			edges = function()
				local raw = { 0, -1, 1, lo, hi }
				local out = {}
				local seen = {}
				for i = 1, #raw do
					local v = raw[i]
					if v >= lo and v <= hi and not seen[v] then
						seen[v] = true
						table.insert(out, v)
					end
				end
				return out
			end,
			generate = function(rng)
				return lo + math.floor(rng() * (hi - lo + 1))
			end,
			shrink = function(v)
				local target = if lo <= 0 and hi >= 0 then 0 else lo
				if v == target then
					return {}
				end
				local cands = { target }
				local mid = math.floor(target + (v - target) / 2)
				if mid ~= target and mid ~= v then
					table.insert(cands, mid)
				end
				local step = if v > target then v - 1 else v + 1
				if step ~= target and step ~= mid and step ~= v then
					table.insert(cands, step)
				end
				return cands
			end,
		}
	end

	function arb.number(minVal, maxVal)
		local lo = tonumber(minVal) or -1000
		local hi = tonumber(maxVal) or 1000
		if lo > hi then
			lo, hi = hi, lo
		end
		return {
			_isArb = true,
			edges = function()
				local raw = { 0, -0.5, 0.5, -1, 1, lo, hi }
				local out = {}
				for i = 1, #raw do
					local v = raw[i]
					if v >= lo and v <= hi then
						table.insert(out, v)
					end
				end
				return out
			end,
			generate = function(rng)
				return lo + rng() * (hi - lo)
			end,
			shrink = function(v)
				local target = if lo <= 0 and hi >= 0 then 0 else lo
				if math.abs(v - target) < 1e-6 then
					return {}
				end
				local cands = { target }
				local rounded = math.floor(v)
				if rounded ~= v and rounded >= lo and rounded <= hi then
					table.insert(cands, rounded)
				end
				local mid = target + (v - target) * 0.5
				table.insert(cands, mid)
				return cands
			end,
		}
	end

	function arb.exploitNumber()
		local payloads = { 0, -1, 1, -1e9, 1e9, math.huge, -math.huge, 0 / 0, 1e-9, 9007199254740992, -9007199254740992 }
		return {
			_isArb = true,
			edges = function()
				return table.clone(payloads)
			end,
			generate = function(rng)
				if rng() < 0.35 then
					return payloads[1 + math.floor(rng() * #payloads)]
				end
				return (rng() - 0.5) * 2000000
			end,
			shrink = function(v)
				if v ~= v then
					return { 0, -1 }
				end
				if v == 0 then
					return {}
				end
				if v == math.huge or v == -math.huge then
					return { 0, -1, 1e9, -1e9 }
				end
				local cands = { 0, -1 }
				local half = math.floor(v / 2)
				if half ~= v then
					table.insert(cands, half)
				end
				return cands
			end,
		}
	end

	function arb.string(maxLen)
		local cap = math.max(1, math.floor(maxLen or 32))
		local alphabet = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 _-./"
		local alphaLen = #alphabet
		return {
			_isArb = true,
			edges = function()
				return { "", " ", "\0", "a", string.rep("x", math.min(cap, 64)) }
			end,
			generate = function(rng)
				local len = math.floor(rng() * (cap + 1))
				local chars = table.create(len)
				for i = 1, len do
					local idx = 1 + math.floor(rng() * alphaLen)
					chars[i] = string.sub(alphabet, idx, idx)
				end
				return table.concat(chars)
			end,
			shrink = function(s)
				local n = #s
				if n == 0 then
					return {}
				end
				local cands = { "" }
				if n > 1 then
					table.insert(cands, string.sub(s, 1, math.floor(n / 2)))
					table.insert(cands, string.sub(s, 1, n - 1))
					table.insert(cands, string.sub(s, 2, n))
				end
				return cands
			end,
		}
	end

	function arb.bool()
		return {
			_isArb = true,
			edges = function()
				return { false, true }
			end,
			generate = function(rng)
				return rng() >= 0.5
			end,
			shrink = function(v)
				if v == true then
					return { false }
				end
				return {}
			end,
		}
	end

	function arb.oneOf(choices)
		assert(type(choices) == "table" and #choices > 0, "arb.oneOf requires a non-empty array")
		return {
			_isArb = true,
			edges = function()
				return table.clone(choices)
			end,
			generate = function(rng)
				return choices[1 + math.floor(rng() * #choices)]
			end,
			shrink = function(v)
				local out = {}
				for i = 1, #choices do
					if choices[i] == v then
						break
					end
					table.insert(out, choices[i])
				end
				return out
			end,
		}
	end

	function arb.array(elemArb, minLen, maxLen)
		if maxLen == nil and minLen ~= nil then
			maxLen = minLen
			minLen = 0
		end
		local lo = math.max(0, math.floor(minLen or 0))
		local hi = math.max(lo, math.floor(maxLen or 12))
		return {
			_isArb = true,
			edges = function()
				local out = {}
				if lo == 0 then
					table.insert(out, {})
				end
				local eList = elemArb.edges()
				if #eList > 0 then
					local one = {}
					for i = 1, math.max(1, lo) do
						one[i] = eList[((i - 1) % #eList) + 1]
					end
					table.insert(out, one)
				end
				return out
			end,
			generate = function(rng)
				local len = lo + math.floor(rng() * (hi - lo + 1))
				local out = table.create(len)
				for i = 1, len do
					out[i] = elemArb.generate(rng)
				end
				return out
			end,
			shrink = function(arr)
				local cands = {}
				local n = #arr
				if n > lo then
					if lo == 0 then
						table.insert(cands, {})
					end
					local halfLen = math.max(lo, math.floor(n / 2))
					if halfLen < n then
						local half = {}
						for i = 1, halfLen do
							half[i] = arr[i]
						end
						table.insert(cands, half)
					end
					local dropLast = {}
					for i = 1, n - 1 do
						dropLast[i] = arr[i]
					end
					table.insert(cands, dropLast)
				end
				for i = 1, math.min(n, 4) do
					local elemShrinks = elemArb.shrink(arr[i])
					for j = 1, math.min(#elemShrinks, 2) do
						local copy = table.clone(arr)
						copy[i] = elemShrinks[j]
						table.insert(cands, copy)
					end
				end
				return cands
			end,
		}
	end

	function arb.record(schema)
		local keys = {}
		for k in pairs(schema) do
			table.insert(keys, k)
		end
		table.sort(keys, function(a, b)
			return tostring(a) < tostring(b)
		end)
		return {
			_isArb = true,
			edges = function()
				local out = {}
				local fieldEdges = {}
				local maxCount = 0
				for i = 1, #keys do
					local k = keys[i]
					local e = schema[k].edges()
					fieldEdges[k] = e
					if #e > maxCount then
						maxCount = #e
					end
				end
				for idx = 1, math.min(maxCount, 12) do
					local rec = {}
					for i = 1, #keys do
						local k = keys[i]
						local e = fieldEdges[k]
						if #e > 0 then
							rec[k] = e[((idx - 1) % #e) + 1]
						end
					end
					table.insert(out, rec)
				end
				return out
			end,
			generate = function(rng)
				local rec = {}
				for i = 1, #keys do
					local k = keys[i]
					rec[k] = schema[k].generate(rng)
				end
				return rec
			end,
			shrink = function(rec)
				local cands = {}
				for i = 1, #keys do
					local k = keys[i]
					local fieldShrinks = schema[k].shrink(rec[k])
					for j = 1, #fieldShrinks do
						local copy = table.clone(rec)
						copy[k] = fieldShrinks[j]
						table.insert(cands, copy)
					end
				end
				return cands
			end,
		}
	end

	local function registerPropTest(name, schemaOrArb, propFn, propOpts)
		propOpts = propOpts or {}
		local generator = if type(schemaOrArb) == "table" and schemaOrArb._isArb
			then schemaOrArb
			else arb.record(schemaOrArb)
		local totalRuns = math.max(1, math.floor(propOpts.runs or 100))
		local seed = math.floor(tonumber(propOpts.seed) or 0x5EED1234)
		local maxShrinks = math.max(0, math.floor(propOpts.maxShrinks or 60))

		registerTest(name, function()
			local rng = makePropRng(seed)
			local edges = generator.edges()
			local runCount = 0

			local function runSample(sample)
				runCount += 1
				local ok, err = pcall(propFn, sample)
				if ok then
					return true
				end
				local bestSample = sample
				local bestErr = tostring(err)
				local shrinks = 0
				while shrinks < maxShrinks do
					local improved = false
					local candidates = generator.shrink(bestSample)
					for c = 1, #candidates do
						local cand = candidates[c]
						local cOk, cErr = pcall(propFn, cand)
						if not cOk then
							bestSample = cand
							bestErr = tostring(cErr)
							shrinks += 1
							improved = true
							break
						end
					end
					if not improved then
						break
					end
				end
				local sampleText = string.gsub(prettySerialize(bestSample), "\n", " ")
				error(
					string.format(
						"Property failed after %d run(s) (shrunk %dx, seed = %d)\n  Counterexample: %s\n  Failure: %s\nHint: pass { seed = %d } to replay this exact counterexample",
						runCount,
						shrinks,
						seed,
						sampleText,
						bestErr,
						seed
					),
					0
				)
			end

			for e = 1, math.min(#edges, totalRuns) do
				runSample(edges[e])
			end
			while runCount < totalRuns do
				runSample(generator.generate(rng))
			end
		end)
	end

	-- Makes the functions that register tests. `wrap` changes the body of each test.
	local function createTestFunction(wrap)
		local function testWith(options)
			return function(name, fn)
				registerTest(name, if wrap and type(fn) == "function" then wrap(fn) else fn, options)
			end
		end
		return callable(testWith(nil), {
			skip = callable(testWith({ skip = true })),
			only = callable(testWith({ only = true })),
			todo = function(name)
				registerTest(name, function() end, { skip = true })
			end,
			-- Passes when the test fails.
			failing = function(name, fn)
				registerTest(name, function(...)
					if tryCall(if wrap then wrap(fn) else fn, ...) then
						error("This test should fail, but it passed", 0)
					end
				end)
			end,
		})
	end
	local testFn = createTestFunction(nil)
	testFn.prop = registerPropTest
	testFn.chaos = function(name, chaosOptions)
		-- Every scenario gets its own time and memory limit, not the whole test.
		registerTest(name, function()
			opts.chaos.run(name, chaosOptions, function(fn)
				if host.runGuarded then
					return host.runGuarded(fn)
				end
				return pcall(fn)
			end)
		end, { guardsItself = true })
	end

	-- A Jest test can take a `done` callback or return a promise, and is over when that settles.
	local function waitForJestBody(fn)
		return function()
			local thread = coroutine.running()
			local settled, isWaiting, ok, problem = false, false, true, nil
			local function settle(isOk, value)
				if settled then
					return
				end
				settled, ok, problem = true, isOk, value
				if isWaiting then
					opts.resume(thread)
				end
			end
			local promise
			if (debug.info(fn, "a")) > 0 then
				fn(function(err)
					settle(err == nil, err)
				end)
			else
				promise = fn()
				if type(promise) ~= "table" or type(promise.andThen) ~= "function" then
					return
				end
				promise:andThen(function()
					settle(true)
				end, function(err)
					settle(false, err)
				end)
			end
			if not settled then
				isWaiting = true
				coroutine.yield()
			end
			if not ok then
				error(problem, 0)
			end
		end
	end
	local jestTest = createTestFunction(waitForJestBody)

	local function hasAnyOnly(suite)
		if suite.only then
			return true
		end
		for i = 1, #suite.tests do
			if suite.tests[i].only then
				return true
			end
		end
		for i = 1, #suite.children do
			if hasAnyOnly(suite.children[i]) then
				return true
			end
		end
		return false
	end

	local function makeShuffleRng(seed)
		local state = bit32.band(math.floor(tonumber(seed) or 1), 0xFFFFFFFF)
		if state == 0 then
			state = 0x9E3779B9
		end
		return function()
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			return state / 4294967296
		end
	end

	local function shuffleCopy(list, rng)
		local copy = table.clone(list)
		if not rng then
			return copy
		end
		for i = #copy, 2, -1 do
			local j = 1 + math.floor(rng() * i)
			copy[i], copy[j] = copy[j], copy[i]
		end
		return copy
	end

	local function runAll(filter, bail, shuffleSeed)
		local results = {}
		local anyOnly = hasAnyOnly(rootSuite)
		local bailed = false
		local shuffleRng = if shuffleSeed ~= nil then makeShuffleRng(shuffleSeed) else nil

		local function collectAncestors(suite)
			local chain = {}
			local cur = suite
			while cur do
				table.insert(chain, 1, cur)
				cur = cur.parent
			end
			return chain
		end

		local function runSuite(suite, path, inheritedSkip, inheritedOnly)
			if bailed then
				return
			end
			local nextPath = table.clone(path)
			if suite.name ~= "" then
				table.insert(nextPath, suite.name)
			end
			local isSkipped = inheritedSkip or suite.skip
			local isOnly = inheritedOnly or suite.only

			local function runGuardedCall(fn, context)
				local function body()
					return opts.runYielding(fn, context)
				end
				if host.runGuarded then
					return host.runGuarded(body)
				end
				return pcall(body)
			end

			local beforeAllErr = nil
			if not isSkipped then
				for i = 1, #suite.beforeAll do
					local ok, err = runGuardedCall(suite.beforeAll[i], suite.context)
					if not ok then
						beforeAllErr = tostring(err)
						break
					end
				end
			end

			local ancestors = collectAncestors(suite)
			local orderedTests = shuffleCopy(suite.tests, shuffleRng)

			for i = 1, #orderedTests do
				if bailed then
					break
				end
				local tc = orderedTests[i]
				local fullName = if #nextPath > 0
					then table.concat(nextPath, " > ") .. " > " .. tc.name
					else tc.name

				if filter and filter ~= "" and string.find(string.lower(fullName), string.lower(filter), 1, true) == nil then
					continue
				end

				if isSkipped or tc.skip or (anyOnly and not (isOnly or tc.only)) then
					table.insert(results, {
						suite = nextPath,
						name = tc.name,
						status = "skip",
						durationMs = 0,
						error = nil,
					})
					continue
				end

				currentTestFullName = fullName
				local context = setmetatable({}, { __index = suite.context })
				local startSec = host.nowSeconds()
				local status = "pass"
				local errMsg = nil

				if beforeAllErr then
					status = "fail"
					errMsg = "beforeAll failed: " .. beforeAllErr
				else
					local hookErr = nil
					for a = 1, #ancestors do
						for h = 1, #ancestors[a].beforeEach do
							local ok, err = runGuardedCall(ancestors[a].beforeEach[h], context)
							if not ok then
								hookErr = "beforeEach failed: " .. tostring(err)
								break
							end
						end
						if hookErr then
							break
						end
					end

					if hookErr then
						status = "fail"
						errMsg = hookErr
					else
						local ok, err = (if tc.guardsItself then pcall else runGuardedCall)(tc.fn, context)
						if not ok then
							status = "fail"
							errMsg = tostring(err)
						end
					end

					for a = #ancestors, 1, -1 do
						for h = 1, #ancestors[a].afterEach do
							local ok, err = runGuardedCall(ancestors[a].afterEach[h], context)
							if not ok and status == "pass" then
								status = "fail"
								errMsg = "afterEach failed: " .. tostring(err)
							end
						end
					end
				end

				local background = opts.takeBackgroundError()
				if background and (status == "pass" or string.find(errMsg, "^Still waiting")) then
					status = "fail"
					errMsg = background .. " (in a thread or event handler)"
				end

				local elapsedMs = (host.nowSeconds() - startSec) * 1000
				table.insert(results, {
					suite = nextPath,
					name = tc.name,
					status = status,
					durationMs = elapsedMs,
					error = errMsg,
				})

				if status == "fail" and bail then
					bailed = true
				end
			end

			local orderedChildren = shuffleCopy(suite.children, shuffleRng)
			for i = 1, #orderedChildren do
				runSuite(orderedChildren[i], nextPath, isSkipped, isOnly)
			end

			if not isSkipped then
				for i = 1, #suite.afterAll do
					runGuardedCall(suite.afterAll[i], suite.context)
				end
			end
		end

		runSuite(rootSuite, {}, false, false)
		flushSnapshots()
		return results
	end

	local hooks = {}
	for _, name in { "beforeAll", "afterAll", "beforeEach", "afterEach" } do
		hooks[name] = function(fn)
			table.insert(currentSuite[name], fn)
		end
	end

	local function createExpectFunction(isJest)
		local library = Jest.asymmetricMatchers(function(a, b)
			return (deepEqual(a, b))
		end, formatValue)
		function library.extend(matchers)
			for name, implementation in matchers do
				customMatchers[name] = { run = implementation, isJest = isJest }
			end
		end
		return setmetatable(library, {
			__call = function(_, actual)
				return createExpect(actual, false)
			end,
		})
	end

	-- What `require(...JestGlobals)` returns.
	local jestGlobals = table.freeze({
		describe = describe,
		fdescribe = describe.only,
		xdescribe = describe.skip,
		test = jestTest,
		xtest = jestTest.skip,
		it = jestTest,
		fit = jestTest.only,
		xit = jestTest.skip,
		beforeAll = hooks.beforeAll,
		afterAll = hooks.afterAll,
		beforeEach = hooks.beforeEach,
		afterEach = hooks.afterEach,
		expect = createExpectFunction(true),
		jest = Jest.jest,
	})

	return {
		jestGlobals = jestGlobals,
		api = {
			describe = describe,
			test = testFn,
			it = testFn,
			beforeAll = hooks.beforeAll,
			afterAll = hooks.afterAll,
			beforeEach = hooks.beforeEach,
			afterEach = hooks.afterEach,
			expect = createExpectFunction(false),
			testez = {
				describeFOCUS = describe.only,
				describeSKIP = describe.skip,
				fdescribe = describe.only,
				xdescribe = describe.skip,
				itFOCUS = testFn.only,
				itSKIP = testFn.skip,
				itFIXME = testFn.skip,
				fit = testFn.only,
				xit = testFn.skip,
				FOCUS = function()
					currentSuite.only = true
				end,
				SKIP = function()
					currentSuite.skip = true
				end,
				FIXME = function()
					currentSuite.skip = true
				end,
			},
			mock = mock,
			arb = arb,
		},
		runAll = runAll,
		shareGlobals = shareGlobals,
	}
end
