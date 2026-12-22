local host, embedded, defaultTree, workspaceRoot, luaurcAliases, quietPrint = ...

-- One world is one shared timeline. A normal sandbox owns its world. In a cluster every
-- server has its own scheduler on the same world, so killing a server drops only its threads.
local activeWorld = nil

-- An error in a spawned thread or an event handler does not stop the code that started it, as in
-- Roblox. It is kept here, and the running test fails with it when the test ends.
local backgroundErrors = {}

-- Luau adds the line to an error of a script, but not to one that rbxtest itself raises. This adds
-- the line of the script that made the call. `thread` is a dead coroutine, or nil for this one.
local function withUserLine(message, thread)
	if
		type(message) ~= "string"
		or message == "not enough memory"
		or string.find(message, host.timeoutMarker, 1, true)
		or string.find(message, host.memoryLimitMarker, 1, true)
	then
		return message
	end
	local own = string.match(message, "^rbxtest/[%w_]+%.luau:%d+: (.*)$")
	if own then
		message = own
	else
		local firstLine = string.match(message, "^[^\n]*")
		if string.find(firstLine, "%.luau?:%d") or string.find(firstLine, "%.rbx[lm]x?::.*:%d") then
			return message
		end
	end
	local level = if thread then 0 else 1
	while true do
		local source, line
		if thread then
			source, line = debug.info(thread, level, "sl")
		else
			source, line = debug.info(level, "sl")
		end
		if source == nil then
			return message
		elseif line > 0 and string.sub(source, 1, 8) ~= "rbxtest/" then
			return string.format("%s:%d: %s", source, line, message)
		end
		level += 1
	end
end

local function takeBackgroundError(from)
	local first = backgroundErrors[(from or 0) + 1]
	for i = #backgroundErrors, (from or 0) + 1, -1 do
		backgroundErrors[i] = nil
	end
	return first
end

-- For calls that run other threads on purpose, such as Clock:Advance: their errors belong to the call.
local function raiseBackgroundError(run, ...)
	local known = #backgroundErrors
	run(...)
	local message = takeBackgroundError(known)
	if message then
		error(message, 0)
	end
end

local function createWorld()
	return {
		now = 0,
		timers = {},
		deferred = {},
		cancelled = setmetatable({}, { __mode = "k" }),
		order = 0,
		runServices = {},
		frame = 1 / 60,
		current = nil,
	}
end

-- In the order Roblox fires them. Only Stepped also gets the time.
local FRAME_SIGNALS =
	{ "PreAnimation", "Stepped", "PreSimulation", "PostSimulation", "Heartbeat", "PreRender", "RenderStepped" }

-- `world.timers` is a binary heap with the next timer first. Timers of dead or cancelled threads
-- stay in it until they come up.
local function isEarlier(a, b)
	return a.wakeAt < b.wakeAt or (a.wakeAt == b.wakeAt and a.order < b.order)
end

local function pushTimer(timers, timer)
	local index = #timers + 1
	while index > 1 do
		local parent = index // 2
		if not isEarlier(timer, timers[parent]) then
			break
		end
		timers[index] = timers[parent]
		index = parent
	end
	timers[index] = timer
end

local function popTimer(timers)
	local first = timers[1]
	local count = #timers - 1
	local last = timers[count + 1]
	timers[count + 1] = nil
	if count == 0 then
		return first
	end
	local index = 1
	while true do
		local child = index * 2
		if child > count then
			break
		elseif child < count and isEarlier(timers[child + 1], timers[child]) then
			child += 1
		end
		if not isEarlier(timers[child], last) then
			break
		end
		timers[index] = timers[child]
		index = child
	end
	timers[index] = last
	return first
end

local function createScheduler(world, owner)
	world = world or createWorld()
	owner = owner or {}
	local cancelled = world.cancelled
	local onThreadCreated = nil

	local scheduler = {}

	function scheduler.setThreadHook(fn)
		onThreadCreated = fn
	end

	local function resumeSafe(thread, ...)
		if owner.dead or cancelled[thread] or coroutine.status(thread) == "dead" then
			return
		end
		if coroutine.status(thread) == "normal" then
			table.insert(world.deferred, { resume = resumeSafe, thread = thread, args = table.pack(...) })
			return
		end
		local previous = world.current
		world.current = owner
		local ok, err = coroutine.resume(thread, ...)
		world.current = previous
		if not ok then
			local message = tostring(withUserLine(err, thread))
			if owner.onError then
				owner.onError(message)
			elseif
				string.find(message, host.timeoutMarker, 1, true)
				or string.find(message, host.memoryLimitMarker, 1, true)
			then
				error(message, 0)
			else
				table.insert(backgroundErrors, message)
			end
		end
	end

	function scheduler.now()
		return world.now
	end

	function scheduler.frame()
		return world.frame
	end

	function scheduler.bindRunService(rs)
		table.insert(world.runServices, { service = rs, owner = owner })
	end

	function scheduler.resumeThread(thread, ...)
		resumeSafe(thread, ...)
	end

	local function toThread(name, position, target)
		local kind = type(target)
		if kind == "thread" then
			return target
		elseif kind == "function" then
			return coroutine.create(target)
		end
		local fn = scheduler.toFunction(target)
		if fn == nil then
			error(
				string.format(
					"invalid argument #%d to '%s' (function or thread expected, got %s)",
					position,
					name,
					kind
				),
				0
			)
		end
		return coroutine.create(fn)
	end

	-- A mock is a table that can be called, but it stands for a function.
	function scheduler.toFunction(value)
		if type(value) == "table" and rawget(value, "_isMock") then
			return function(...)
				return value(...)
			end
		end
		return if type(value) == "function" then value else nil
	end

	function scheduler.spawn(fnOrThread, ...)
		local thread = toThread("spawn", 1, fnOrThread)
		if onThreadCreated then
			onThreadCreated(thread)
		end
		resumeSafe(thread, ...)
		return thread
	end

	function scheduler.defer(fnOrThread, ...)
		local thread = toThread("defer", 1, fnOrThread)
		if onThreadCreated then
			onThreadCreated(thread)
		end
		table.insert(world.deferred, { resume = resumeSafe, thread = thread, args = table.pack(...) })
		return thread
	end

	function scheduler.delay(duration, fnOrThread, ...)
		local thread = toThread("delay", 2, fnOrThread)
		if onThreadCreated then
			onThreadCreated(thread)
		end
		world.order += 1
		local waitSecs = math.max(0, tonumber(duration) or 0)
		pushTimer(world.timers, {
			wakeAt = world.now + waitSecs,
			startedAt = world.now,
			order = world.order,
			resume = resumeSafe,
			owner = owner,
			thread = thread,
			args = table.pack(...),
			isWait = false,
		})
		return thread
	end

	function scheduler.wait(duration)
		local thread = coroutine.running()
		assert(thread ~= nil, "task.wait must be called inside a coroutine")
		if activeWorld ~= nil and activeWorld ~= world then
			error(
				"This task library belongs to the spec file, not to a simulated server. Inside a chaos test use the global 'task' and 'game' directly instead of locals captured at the top of the spec.",
				2
			)
		end
		world.order += 1
		local rawWait = tonumber(duration)
		local shortest = if world.serversOnly then world.frame else 0
		local waitSecs = if rawWait == nil or rawWait <= shortest then world.frame else rawWait
		local wakeAt = world.now + waitSecs
		if wakeAt - world.now < waitSecs then
			wakeAt += 1e-9
		end
		pushTimer(world.timers, {
			wakeAt = wakeAt,
			startedAt = world.now,
			order = world.order,
			resume = resumeSafe,
			owner = owner,
			thread = thread,
			args = nil,
			isWait = true,
		})
		return coroutine.yield()
	end

	function scheduler.cancel(thread)
		if type(thread) == "thread" then
			cancelled[thread] = true
			if coroutine.status(thread) == "suspended" then
				pcall(coroutine.close, thread)
			end
		end
	end

	function scheduler.flushDeferred()
		local guard = 0
		while #world.deferred > 0 do
			guard += 1
			if guard > 50000 then
				error("Infinite task.defer loop detected", 2)
			end
			local batch = world.deferred
			world.deferred = {}
			for i = 1, #batch do
				local item = batch[i]
				item.resume(item.thread, table.unpack(item.args, 1, item.args.n))
			end
		end
	end

	local function isAlive(timer)
		return not timer.owner.dead and not cancelled[timer.thread] and coroutine.status(timer.thread) ~= "dead"
	end

	-- The next timer whose thread still exists. It stays in the heap.
	local function nextTimer()
		local timers = world.timers
		while timers[1] ~= nil and not isAlive(timers[1]) do
			popTimer(timers)
		end
		return timers[1]
	end

	local function popNextDueTimer(limitTime)
		local timer = nextTimer()
		if timer == nil or timer.wakeAt > limitTime + 1e-12 then
			return nil
		end
		return popTimer(world.timers)
	end

	function scheduler.drainTimersUpTo(targetTime)
		local guard = 0
		while true do
			scheduler.flushDeferred()
			local timer = popNextDueTimer(targetTime)
			if not timer then
				break
			end
			guard += 1
			if guard > 100000 then
				error("Clock:Advance exceeded 100,000 scheduled wakeups (possible infinite wait(0) loop)", 2)
			end
			if timer.wakeAt > world.now then
				world.now = timer.wakeAt
			end
			if timer.isWait then
				timer.resume(timer.thread, world.now - timer.startedAt)
			else
				timer.resume(timer.thread, table.unpack(timer.args, 1, timer.args.n))
			end
		end
		scheduler.flushDeferred()
	end

	function scheduler.stepFrame(dt)
		local delta = dt or (1 / 60)
		local target = world.now + delta
		scheduler.drainTimersUpTo(target)
		world.now = target
		for i = 1, #world.runServices do
			local bound = world.runServices[i]
			if bound.owner.dead then
				continue
			end
			local rs = bound.service
			if bound.signals == nil then
				bound.signals = {}
				for index, name in FRAME_SIGNALS do
					bound.signals[index] = rs[name]
				end
			end
			-- Simulated servers never render, so they stop after Heartbeat.
			for index = 1, if world.serversOnly then 5 else 7 do
				local signal = bound.signals[index]
				if not signal:HasListeners() then
					continue
				elseif index == 2 then
					signal:Fire(world.now, delta)
				else
					signal:Fire(delta)
				end
			end
			if world.serversOnly then
				continue
			end
			if rs._RunRenderBindings then
				rs:_RunRenderBindings(delta)
			end
		end
		scheduler.drainTimersUpTo(world.now)
		if host.gcStep and not world.serversOnly then
			host.gcStep(4)
		end
	end

	local function hasFrameListeners()
		for i = 1, #world.runServices do
			local bound = world.runServices[i]
			if not bound.owner.dead and bound.service:_HasFrameListeners(world.serversOnly) then
				return true
			end
		end
		return false
	end

	function scheduler.advance(dt, step)
		assert(type(dt) == "number" and dt >= 0, "Clock:Advance expects a non-negative number of seconds")
		local target = world.now + dt
		if step ~= nil or hasFrameListeners() then
			assert(step == nil or step > 0, "Clock:Advance step must be > 0")
			while true do
				if world.pickFrame then
					world.frame = world.pickFrame(world.now)
				end
				local frameDt = step or world.frame
				if world.now + frameDt >= target - 1e-12 then
					break
				end
				scheduler.stepFrame(frameDt)
			end
			local remainder = target - world.now
			if remainder > 1e-12 then
				scheduler.stepFrame(remainder)
			end
		else
			scheduler.drainTimersUpTo(target)
			world.now = target
		end
	end

	-- Moves the clock from one event to the next until `isDone` returns true. Returns false when
	-- nothing is left that could change the answer, or after `maxSeconds`.
	function scheduler.runUntil(isDone, maxSeconds)
		local limit = world.now + maxSeconds
		while true do
			scheduler.flushDeferred()
			if isDone() then
				return true
			end
			if world.now >= limit then
				return false
			end
			local timer = nextTimer()
			local nextWake = if timer then timer.wakeAt else math.huge
			if hasFrameListeners() then
				scheduler.stepFrame(world.frame)
			elseif nextWake <= limit then
				scheduler.drainTimersUpTo(math.max(nextWake, world.now))
			else
				return false
			end
		end
	end

	-- The seconds until each waiting thread goes on, shortest first.
	function scheduler.pendingWakes()
		local wakes = {}
		for _, timer in world.timers do
			if isAlive(timer) then
				table.insert(wakes, math.max(0, timer.wakeAt - world.now))
			end
		end
		table.sort(wakes)
		return wakes
	end

	function scheduler.clearTimers()
		for _, timer in world.timers do
			scheduler.cancel(timer.thread)
		end
	end

	function scheduler.reset()
		scheduler.clearTimers()
		table.clear(world.timers)
		table.clear(world.deferred)
		world.now = 0
		world.order = 0
	end

	return scheduler
end

local SignalFactory = embedded.signal()
local DataTypesFactory = embedded.datatypes()
local BaseDataTypes = DataTypesFactory(host)
local InstanceFactory = embedded.instance()
local queryDescendants = embedded.query()()
local ClassesFactory = embedded.classes()
local ServicesFactory = embedded.services()
local TestApiFactory = embedded.test_api()
local Limits = embedded.limits()()
local Cloud = embedded.cloud()(host, Limits)
local ChaosFactory = embedded.chaos()
local JestFactory = embedded.jest()
local origOs = os
local origDebug = debug
local aliases = luaurcAliases or {}

local function normalizePosixPath(path)
	local isAbs = string.sub(path, 1, 1) == "/"
	local parts = {}
	for segment in string.gmatch(path, "[^/\\]+") do
		if segment == "." or segment == "" then
			continue
		elseif segment == ".." then
			if #parts > 0 and parts[#parts] ~= ".." then
				table.remove(parts)
			elseif not isAbs then
				table.insert(parts, "..")
			end
		else
			table.insert(parts, segment)
		end
	end
	local joined = table.concat(parts, "/")
	return if isAbs then "/" .. joined else joined
end

local function expandStringRequire(target, callerPath)
	local callerDir = ""
	if callerPath then
		callerDir = string.match(callerPath, "^(.*)/[^/]+$") or ""
	end

	if string.sub(target, 1, 1) == "@" then
		local aliasName, rest = string.match(target, "^@([^/]+)(/?.*)$")
		if aliasName == "self" then
			local selfBase = callerDir
			if callerPath and not string.match(callerPath, "/init%.luau?$") and callerPath ~= "init.luau" and callerPath ~= "init.lua" then
				selfBase = string.gsub(callerPath, "%.luau?$", "")
			end
			local combined = if selfBase ~= "" then selfBase .. rest else string.gsub(rest, "^/", "")
			return normalizePosixPath(combined)
		end
		local mapped = aliasName and aliases[aliasName]
		if mapped then
			return normalizePosixPath(mapped .. rest)
		end
	end

	if string.sub(target, 1, 2) == "./" or string.sub(target, 1, 3) == "../" then
		local combined = if callerDir ~= "" then callerDir .. "/" .. target else target
		return normalizePosixPath(combined)
	end

	return normalizePosixPath(target)
end

-- A mock stands in for a function, so code that checks its callbacks accepts it.
local function rbxTypeof(v)
	return if type(v) == "table" and rawget(v, "_isMock") then "function" else BaseDataTypes.typeof(v)
end

-- The `type` of sandbox code: objects that are userdata in Roblox are tables with a metatable here.
local function rbxType(v)
	local kind = type(v)
	if kind == "table" then
		local name = rbxTypeof(v)
		return if name == "table" or name == "function" then name else "userdata"
	end
	return kind
end

-- Specs written for Jest-Lua load their functions with `require(...JestGlobals)`. They get the
-- ones of rbxtest, whether the package is installed or not.
local jestGlobals = nil
local function isJestGlobals(target)
	if type(target) == "string" then
		return string.match(target, "([^/%.]*)$") == "JestGlobals"
	end
	return rbxTypeof(target) == "Instance" and target.Name == "JestGlobals"
end

local function createSandboxEnv(tree, world, owner)
	local scheduler = createScheduler(world, owner)
	local Signal = SignalFactory(scheduler)
	local DataTypes = table.clone(BaseDataTypes)
	local sandboxDateTime = table.clone(BaseDataTypes.DateTime)
	sandboxDateTime.now = function()
		return BaseDataTypes.DateTime.fromUnixTimestampMillis((1700000000 + scheduler.now()) * 1000)
	end
	DataTypes.DateTime = sandboxDateTime
	local InstanceModule = InstanceFactory(Signal, DataTypes, scheduler, host, queryDescendants)
	InstanceModule.setClassRules(ClassesFactory(Signal, DataTypes, scheduler, InstanceModule))
	local createDataModel = ServicesFactory(InstanceModule, Signal, DataTypes, scheduler, host, Cloud)
	local dm = createDataModel(tree)

	local moduleCache = {}
	local loadingSet = {}
	-- Set by `jest.mock`: module to the function that returns its replacement.
	local mockedModules = {}
	-- Coverage keeps every tracked chunk alive, so chaos tests track only some of their servers.
	local trackCoverage = owner == nil or owner.trackCoverage ~= false

	local taskApi = {
		spawn = scheduler.spawn,
		defer = scheduler.defer,
		delay = scheduler.delay,
		wait = scheduler.wait,
		cancel = scheduler.cancel,
		synchronize = function() end,
		desynchronize = function() end,
	}

	local clockApi = {
		Now = function()
			return scheduler.now()
		end,
		Advance = function(_, dt, step)
			raiseBackgroundError(scheduler.advance, dt, step)
		end,
		Step = function(_, dt)
			raiseBackgroundError(scheduler.stepFrame, dt)
		end,
		Flush = function()
			raiseBackgroundError(scheduler.flushDeferred)
		end,
		Reset = function()
			scheduler.reset()
		end,
	}

	local env = {
		game = dm.game,
		workspace = dm.workspace,
		Players = dm.Players,
		DataStore = dm.DataStore,
		MemoryStore = dm.MemoryStore,
		RunService = dm.RunService,
		CollectionService = dm.CollectionService,
		HttpService = dm.HttpService,
		MarketplaceService = dm.MarketplaceService,
		MessagingService = dm.MessagingService,
		UserInputService = dm.UserInputService,
		ContextActionService = dm.ContextActionService,
		AnalyticsService = dm.AnalyticsService,
		TeleportService = dm.TeleportService,
		PolicyService = dm.PolicyService,
		ReplicatedStorage = dm.ReplicatedStorage,
		ServerStorage = dm.ServerStorage,
		ServerScriptService = dm.ServerScriptService,
		Clock = clockApi,
		task = taskApi,
		Instance = {
			new = InstanceModule.create,
			fromExisting = InstanceModule.fromExisting,
		},
		SetContext = function(_, ctx)
			dm:SetContext(ctx)
		end,
		SetPlaceInfo = function(_, info)
			local st = rawget(dm.game, "_state")
			for k, v in pairs(info) do
				st.props[k] = v
			end
		end,
	}

	local sandboxGlobals = nil

	local function resolvePathString(pathStr)
		local cur = dm.game
		for segment in string.gmatch(pathStr, "[^./]+") do
			if cur == dm.game then
				cur = dm.game:FindFirstChild(segment)
					or if InstanceModule.isService(segment) then dm.game:GetService(segment) else nil
			else
				cur = cur:FindFirstChild(segment)
			end
			if not cur then
				return nil
			end
		end
		return cur
	end

	local function resolveRelativeInstance(target, callerScript)
		if type(callerScript) ~= "table" or rawget(callerScript, "_state") == nil then
			return nil
		end
		local cur = nil
		local rest = nil
		if string.sub(target, 1, 6) == "@self/" then
			cur = callerScript
			rest = string.sub(target, 7)
		elseif target == "@self" then
			return callerScript
		elseif string.sub(target, 1, 6) == "@game/" then
			cur = dm.game
			rest = string.sub(target, 7)
		elseif string.sub(target, 1, 2) == "./" then
			cur = callerScript.Parent
			rest = string.sub(target, 3)
		elseif string.sub(target, 1, 3) == "../" then
			cur = callerScript.Parent
			rest = target
		else
			return nil
		end

		if not cur then
			return nil
		end

		for seg in string.gmatch(rest, "[^/]+") do
			if seg == "." or seg == "" then
				continue
			elseif seg == ".." then
				cur = cur.Parent
			elseif cur == dm.game then
				cur = dm.game:GetService(seg)
			else
				cur = cur:FindFirstChild(seg)
			end
			if not cur then
				return nil
			end
		end
		return cur
	end

	local function requireTarget(target, callerPath, callerScript, skipMocks)
		if jestGlobals ~= nil and isJestGlobals(target) then
			return jestGlobals
		elseif type(target) == "string" then
			local relInst = resolveRelativeInstance(target, callerScript)
			if relInst and relInst:IsA("ModuleScript") then
				return requireTarget(relInst, callerPath, callerScript)
			end
			local inst = resolvePathString(target)
			if inst and inst:IsA("ModuleScript") then
				return requireTarget(inst, callerPath, callerScript)
			end
			local expanded = expandStringRequire(target, callerPath)
			local resolvedFile = host.resolveFile(expanded)
			if not resolvedFile then
				error("Cannot resolve module '" .. tostring(target) .. "' (checked " .. expanded .. ")", 0)
			end
			if moduleCache[resolvedFile] ~= nil then
				return moduleCache[resolvedFile].value
			end
			if loadingSet[resolvedFile] then
				error("Circular require detected for " .. resolvedFile, 0)
			end
			loadingSet[resolvedFile] = true
			local src = host.readFile(resolvedFile)
			local modEnv = setmetatable({
				require = function(t)
					return requireTarget(t, resolvedFile, nil)
				end,
			}, { __index = sandboxGlobals })
			local ok, result = xpcall(function()
				local chunk = host.compileModule(resolvedFile, src, modEnv, trackCoverage)
				return chunk()
			end, withUserLine)
			loadingSet[resolvedFile] = nil
			if not ok then
				error(tostring(result), 0)
			end
			moduleCache[resolvedFile] = { value = result }
			return result
		end

		assert(
			type(target) == "table" and rawget(target, "_state") ~= nil and target:IsA("ModuleScript"),
			"require() expects a ModuleScript Instance or module path string"
		)

		local mocked = if skipMocks then nil else mockedModules[target]
		if mocked ~= nil then
			mocked.value = if mocked.isLoaded then mocked.value else mocked.factory()
			mocked.isLoaded = true
			return mocked.value
		end
		if moduleCache[target] ~= nil then
			return moduleCache[target].value
		end
		if loadingSet[target] then
			error("Circular require detected for " .. target:GetFullName(), 0)
		end

		loadingSet[target] = true
		local st = rawget(target, "_state")
		local chunkPath = st.sourcePath or target:GetFullName()
		local source = st.source or ""

		local modEnv = setmetatable({
			script = target,
			require = function(t)
				return requireTarget(t, chunkPath, target)
			end,
		}, { __index = sandboxGlobals })

		local ok, result = xpcall(function()
			local chunk = host.compileModule(chunkPath, source, modEnv, trackCoverage)
			return chunk()
		end, withUserLine)
		loadingSet[target] = nil

		if not ok then
			error(result, 0)
		end

		moduleCache[target] = { value = result }
		return result
	end

	-- Two readings of a real clock are never equal, and libraries such as Fusion rely on that to
	-- order events. The first reading at a moment is exact, later ones move on by a microsecond.
	local function createTickingClock(offset)
		local last = -math.huge
		return function()
			last = math.max(offset + scheduler.now(), last + 1e-6)
			return last
		end
	end

	local virtualOs = table.clone(origOs)
	virtualOs.clock = createTickingClock(0)
	virtualOs.time = function(t)
		if t ~= nil then
			return origOs.time(t)
		end
		return math.floor(1700000000 + scheduler.now())
	end

	local virtualUtf8 = table.clone(utf8)
	virtualUtf8.nfcnormalize = host.nfcNormalize
	virtualUtf8.nfdnormalize = host.nfdNormalize
	-- Gives the first and the last byte of each character that a reader sees, such as an emoji of several codes.
	virtualUtf8.graphemes = function(text, first, last)
		local start = first or 1
		local ends = host.graphemeEnds(string.sub(text, start, last or -1))
		local index, from = 0, start
		return function()
			index += 1
			local offset = ends[index]
			if offset == nil then
				return nil
			end
			local begin = from
			from = start + offset
			return begin, from - 1
		end
	end

	local virtualDebug = table.clone(origDebug)
	local origDebugInfo = origDebug.info
	virtualDebug.info = function(a, b, c)
		local what = if type(a) == "thread" then c else b
		local adjA = if type(a) == "number" then (a + 1) else a
		local res = table.pack(origDebugInfo(adjA, b, c))
		if type(what) == "string" then
			local sIdx = string.find(what, "s", 1, true)
			if sIdx and type(res[sIdx]) == "string" then
				res[sIdx] = string.gsub(res[sIdx], "%.luau$", "")
				res[sIdx] = string.gsub(res[sIdx], "%.lua$", "")
			end
		end
		return table.unpack(res, 1, res.n)
	end
	local threadCategories = setmetatable({}, { __mode = "k" })
	scheduler.setThreadHook(function(childThread)
		local parent = coroutine.running()
		if parent and threadCategories[parent] and not threadCategories[childThread] then
			threadCategories[childThread] = threadCategories[parent]
		end
	end)
	virtualDebug.profilebegin = function() end
	virtualDebug.profileend = function() end
	virtualDebug.setmemorycategory = function(cat)
		local co = coroutine.running()
		if co then
			threadCategories[co] = tostring(cat or "default")
		end
	end
	virtualDebug.resetmemorycategory = function()
		local co = coroutine.running()
		if co then
			threadCategories[co] = nil
		end
	end
	virtualDebug.getmemorycategory = function()
		local co = coroutine.running()
		return (co and threadCategories[co]) or "default"
	end

	local rootGlobals = getfenv()
	local function formatLogArgs(...)
		local n = select("#", ...)
		local parts = table.create(n)
		for i = 1, n do
			parts[i] = tostring(select(i, ...))
		end
		return table.concat(parts, " ")
	end
	local sandboxPrint = function(...)
		if dm.LogService and dm.LogService._Emit then
			dm.LogService:_Emit(formatLogArgs(...), DataTypes.Enum.MessageType.MessageOutput)
		end
		if not quietPrint then
			rootGlobals.print(...)
		end
	end
	local sandboxWarn = function(...)
		if dm.LogService and dm.LogService._Emit then
			dm.LogService:_Emit(formatLogArgs(...), DataTypes.Enum.MessageType.MessageWarning)
		end
		if not quietPrint then
			rootGlobals.print("[warn]", ...)
		end
	end
	local function legacyDelay(duration, fn)
		local startedAt = scheduler.now()
		scheduler.delay(math.max(duration, scheduler.frame()), function()
			fn(scheduler.now() - startedAt, scheduler.now())
		end)
	end

	-- Few scripts use these, so the instances appear on the first call.
	local globalSettings = nil
	local function getGlobalSettings()
		if globalSettings == nil then
			globalSettings = InstanceModule.new("GlobalSettings")
			local groups = { Rendering = "RenderSettings", Physics = "PhysicsSettings", Network = "NetworkSettings" }
			for name, className in groups do
				local group = InstanceModule.new(className)
				group.Name = name
				group.Parent = globalSettings
			end
		end
		return globalSettings
	end
	local userSettings = nil
	local function getUserSettings()
		if userSettings == nil then
			local gameSettings = InstanceModule.new("UserGameSettings")
			userSettings = InstanceModule.new("UserSettings")
			rawget(userSettings, "_state").extras.GetService = function(_, name)
				if name ~= "UserGameSettings" then
					error("'" .. tostring(name) .. "' is not a valid Service name", 2)
				end
				return gameSettings
			end
		end
		return userSettings
	end

	sandboxGlobals = setmetatable({
		game = dm.game,
		workspace = dm.workspace,
		task = taskApi,
		os = virtualOs,
		debug = virtualDebug,
		print = sandboxPrint,
		warn = sandboxWarn,
		Instance = {
			new = InstanceModule.create,
			fromExisting = InstanceModule.fromExisting,
		},
		typeof = rbxTypeof,
		type = rbxType,
		tick = createTickingClock(1700000000),
		time = function()
			return scheduler.now()
		end,
		-- The old globals differ from `task`: `spawn` never runs its function right away, and the
		-- functions get the time they waited and the time of the game.
		wait = function(duration)
			return scheduler.wait(duration), scheduler.now()
		end,
		delay = function(duration, fn)
			legacyDelay(tonumber(duration) or 0, fn)
		end,
		spawn = function(fn)
			legacyDelay(0, fn)
		end,
		require = function(t)
			return requireTarget(t, nil)
		end,
		utf8 = virtualUtf8,
		elapsedTime = createTickingClock(0),
		version = function()
			return host.robloxVersion
		end,
		printidentity = function(prefix)
			sandboxPrint((prefix or "Current identity is") .. " 2")
		end,
		stats = function()
			return dm.game:GetService("Stats")
		end,
		settings = getGlobalSettings,
		UserSettings = getUserSettings,
		ypcall = pcall,
		Game = dm.game,
		Workspace = dm.workspace,
		_G = {},
		shared = {},
	}, { __index = rootGlobals })
	for name in DataTypes.globals do
		sandboxGlobals[name] = DataTypes[name]
	end

	function env:require(target, callerPath, callerScript)
		return requireTarget(target, callerPath, callerScript)
	end

	function env:_mockModule(target, factory)
		mockedModules[target] = if factory then { factory = factory } else nil
	end

	function env:_resetModules()
		table.clear(moduleCache)
		for target, mocked in mockedModules do
			mockedModules[target] = { factory = mocked.factory }
		end
	end

	function env:_requireActual(target)
		return requireTarget(target, nil, nil, true)
	end

	function env:RunScript(target)
		local inst = if type(target) == "string" then resolvePathString(target) else target
		assert(
			type(inst) == "table" and rawget(inst, "_state") ~= nil and inst:IsA("LuaSourceContainer"),
			"env:RunScript() expects a Script, LocalScript, or ModuleScript"
		)
		local st = rawget(inst, "_state")
		local chunkPath = st.sourcePath or inst:GetFullName()
		local source = st.source or ""
		local scriptEnv = setmetatable({
			script = inst,
			require = function(t)
				return requireTarget(t, chunkPath, inst)
			end,
		}, { __index = sandboxGlobals })
		local chunk = host.compileModule(chunkPath, source, scriptEnv, trackCoverage)
		return chunk()
	end

	function env:Find(pathStr)
		return resolvePathString(pathStr)
	end

	function env:GetRemote(pathStr)
		local inst = resolvePathString(pathStr)
		assert(inst ~= nil, "Remote not found at path: " .. tostring(pathStr))
		return inst
	end

	function env:CreateClient(localPlayer)
		dm.Players:SetLocalPlayer(localPlayer)

		local clientRunService = setmetatable({
			_state = rawget(dm.RunService, "_state"),
		}, {
			__rbxtype = "Instance",
			__tostring = function()
				return tostring(dm.RunService)
			end,
			__index = function(_, k)
				if k == "IsClient" then
					return function()
						return true
					end
				elseif k == "IsServer" then
					return function()
						return false
					end
				end
				return dm.RunService[k]
			end,
			__newindex = function(_, k, v)
				dm.RunService[k] = v
			end,
		})

		local clientPlayers = setmetatable({
			_state = rawget(dm.Players, "_state"),
		}, {
			__rbxtype = "Instance",
			__tostring = function()
				return tostring(dm.Players)
			end,
			__index = function(_, k)
				if k == "LocalPlayer" then
					return localPlayer
				end
				return dm.Players[k]
			end,
			__newindex = function(_, k, v)
				dm.Players[k] = v
			end,
		})

		local clientGame = setmetatable({
			_state = rawget(dm.game, "_state"),
		}, {
			__rbxtype = "Instance",
			__tostring = function()
				return tostring(dm.game)
			end,
			__index = function(_, k)
				if k == "GetService" then
					return function(_, svcName)
						if svcName == "RunService" then
							return clientRunService
						elseif svcName == "Players" then
							return clientPlayers
						end
						return dm.game:GetService(svcName)
					end
				elseif k == "Players" then
					return clientPlayers
				elseif k == "RunService" then
					return clientRunService
				end
				return dm.game[k]
			end,
			__newindex = function(_, k, v)
				dm.game[k] = v
			end,
		})

		local clientModuleCache = {}
		local clientLoadingSet = {}
		local clientGlobals = nil

		local function clientRequire(target, callerPath, callerScript)
			if type(target) == "string" then
				local relInst = resolveRelativeInstance(target, callerScript)
				if relInst and relInst:IsA("ModuleScript") then
					return clientRequire(relInst, callerPath, callerScript)
				end
				local inst = resolvePathString(target)
				if inst and inst:IsA("ModuleScript") then
					return clientRequire(inst, callerPath, callerScript)
				end
				local expanded = expandStringRequire(target, callerPath)
				local resolvedFile = host.resolveFile(expanded)
				if not resolvedFile then
					error("Cannot resolve module '" .. tostring(target) .. "' (checked " .. expanded .. ")", 0)
				end
				if clientModuleCache[resolvedFile] ~= nil then
					return clientModuleCache[resolvedFile].value
				end
				if clientLoadingSet[resolvedFile] then
					error("Circular require detected for " .. resolvedFile, 0)
				end
				clientLoadingSet[resolvedFile] = true
				local src = host.readFile(resolvedFile)
				local modEnv = setmetatable({
					require = function(t)
						return clientRequire(t, resolvedFile, nil)
					end,
				}, { __index = clientGlobals })
				local ok, result = xpcall(function()
					local chunk = host.compileModule(resolvedFile, src, modEnv, trackCoverage)
					return chunk()
				end, withUserLine)
				clientLoadingSet[resolvedFile] = nil
				if not ok then
					error(tostring(result), 0)
				end
				clientModuleCache[resolvedFile] = { value = result }
				return result
			end

			assert(
				type(target) == "table" and rawget(target, "_state") ~= nil and target:IsA("ModuleScript"),
				"require() expects a ModuleScript Instance or module path string"
			)

			if clientModuleCache[target] ~= nil then
				return clientModuleCache[target].value
			end
			if clientLoadingSet[target] then
				error("Circular require detected for " .. target:GetFullName(), 0)
			end

			clientLoadingSet[target] = true
			local st = rawget(target, "_state")
			local chunkPath = st.sourcePath or target:GetFullName()
			local source = st.source or ""
			local modEnv = setmetatable({
				script = target,
				require = function(t)
					return clientRequire(t, chunkPath, target)
				end,
			}, { __index = clientGlobals })

			local ok, result = xpcall(function()
				local chunk = host.compileModule(chunkPath, source, modEnv, trackCoverage)
				return chunk()
			end, withUserLine)
			clientLoadingSet[target] = nil
			if not ok then
				error(result, 0)
			end
			clientModuleCache[target] = { value = result }
			return result
		end

		clientGlobals = setmetatable({
			game = clientGame,
			_G = {},
			shared = {},
			require = function(t)
				return clientRequire(t, nil, nil)
			end,
		}, { __index = sandboxGlobals })

		local clientView = {
			game = clientGame,
			Players = clientPlayers,
			RunService = clientRunService,
			LocalPlayer = localPlayer,
			_globals = clientGlobals,
		}

		function clientView:require(target, callerPath)
			return clientRequire(target, callerPath, nil)
		end

		function clientView:RunScript(target)
			local inst = if type(target) == "string" then resolvePathString(target) else target
			assert(
				type(inst) == "table" and rawget(inst, "_state") ~= nil and inst:IsA("LuaSourceContainer"),
				"clientView:RunScript() expects a Script, LocalScript, or ModuleScript"
			)
			local st = rawget(inst, "_state")
			local chunkPath = st.sourcePath or inst:GetFullName()
			local source = st.source or ""
			local scriptEnv = setmetatable({
				script = inst,
				require = function(t)
					return clientRequire(t, chunkPath, inst)
				end,
			}, { __index = clientGlobals })
			local chunk = host.compileModule(chunkPath, source, scriptEnv, trackCoverage)
			return chunk()
		end

		return clientView
	end

	env._globals = sandboxGlobals
	env._scheduler = scheduler
	return env
end

local activeDefaultEnv = nil

local sandboxApi = {}

function sandboxApi.create()
	return createSandboxEnv(nil)
end

function sandboxApi.fromRojo(path)
	local tree = host.loadProject(path)
	return createSandboxEnv(tree)
end

function sandboxApi.fromPlace(path)
	local tree = host.loadProject(path)
	return createSandboxEnv(tree)
end

function sandboxApi.fromDefault()
	return createSandboxEnv(defaultTree)
end

local function installDefaultEnv(targetEnv)
	activeDefaultEnv = targetEnv
	sandboxApi.env = targetEnv
	sandboxApi.Clock = targetEnv.Clock
	sandboxApi.Players = targetEnv.Players
	sandboxApi.DataStore = targetEnv.DataStore
	sandboxApi.MemoryStore = targetEnv.MemoryStore
	sandboxApi.RunService = targetEnv.RunService
	sandboxApi.HttpService = targetEnv.HttpService
	sandboxApi.MarketplaceService = targetEnv.MarketplaceService
	sandboxApi.MessagingService = targetEnv.MessagingService
	sandboxApi.CollectionService = targetEnv.CollectionService
	sandboxApi.UserInputService = targetEnv.UserInputService
	sandboxApi.ContextActionService = targetEnv.ContextActionService
	sandboxApi.AnalyticsService = targetEnv.AnalyticsService
	sandboxApi.TeleportService = targetEnv.TeleportService
	sandboxApi.PolicyService = targetEnv.PolicyService
	sandboxApi.TriggerBindToClose = function(maxBudget)
		targetEnv.game:TriggerBindToClose(maxBudget)
	end
end

function sandboxApi.reset()
	local fresh = createSandboxEnv(defaultTree)
	installDefaultEnv(fresh)
	return fresh
end

installDefaultEnv(createSandboxEnv(defaultTree))

local function findInstanceBySourcePath(root, targetPath)
	local st = rawget(root, "_state")
	if st and st.sourcePath == targetPath then
		return root
	end
	if st and st.children then
		for i = 1, #st.children do
			local found = findInstanceBySourcePath(st.children[i], targetPath)
			if found then
				return found
			end
		end
	end
	return nil
end

local lastExpectation = nil
local chaos = ChaosFactory(host, Cloud, Limits, {
	createWorld = createWorld,
	createScheduler = createScheduler,
	createServerEnv = function(world, owner)
		return createSandboxEnv(defaultTree, world, owner)
	end,
	enter = function(world)
		activeWorld = world
		lastExpectation = nil
	end,
	leave = function()
		activeWorld = nil
	end,
	lastExpectation = function()
		return lastExpectation
	end,
})

-- Spec code normally sees the default sandbox. Inside a chaos test it sees the server it runs on.
local function specSandbox()
	local current = activeWorld and activeWorld.current
	return current and current.env or activeDefaultEnv
end

local MAX_YIELD_SECONDS = 600

-- Runs spec code that may yield, as it may in Roblox. While it waits, the virtual clock moves on.
local function runYielding(fn, ...)
	local args = table.pack(...)
	local outcome = nil
	local thread = coroutine.create(function()
		outcome = table.pack(xpcall(fn, withUserLine, table.unpack(args, 1, args.n)))
	end)
	local resumed, problem = coroutine.resume(thread)
	if not resumed then
		-- Only when the memory is full: then even the `table.pack` above fails.
		error(problem, 0)
	end
	local function isDone()
		return outcome ~= nil or coroutine.status(thread) == "dead"
	end
	while not isDone() do
		-- The spec can replace the default sandbox while it runs, so look it up every time.
		local env = activeDefaultEnv
		local finished = env._scheduler.runUntil(function()
			return isDone() or activeDefaultEnv ~= env
		end, MAX_YIELD_SECONDS)
		if not finished then
			coroutine.close(thread)
			error(
				string.format(
					"Still waiting after everything else finished (gave up at %.1f virtual seconds). A signal, WaitForChild or coroutine.yield() was never resumed.",
					env._scheduler.now()
				),
				0
			)
		end
	end
	if outcome == nil then
		error("The test thread was cancelled before it finished.", 0)
	elseif not outcome[1] then
		error(outcome[2], 0)
	end
	return table.unpack(outcome, 2, outcome.n)
end

local controller = {}

function controller.runSpec(specPath, specSource, filter, bail, updateSnapshots, isCi, shuffleSeed)
	local specEnv = nil
	local function clock()
		return activeDefaultEnv._scheduler
	end
	local jest = JestFactory({
		typeof = rbxTypeof,
		advance = function(seconds)
			raiseBackgroundError(clock().advance, seconds)
		end,
		pendingWakes = function()
			return clock().pendingWakes()
		end,
		clearTimers = function()
			clock().clearTimers()
		end,
		mockModule = function(target, factory)
			activeDefaultEnv:_mockModule(target, factory)
		end,
		resetModules = function()
			activeDefaultEnv:_resetModules()
		end,
		requireActual = function(target)
			return activeDefaultEnv:_requireActual(target)
		end,
	})
	local testRunner = TestApiFactory(host, {
		jest = jest,
		typeof = rbxTypeof,
		resume = function(thread)
			clock().spawn(thread)
		end,
		specPath = specPath,
		specGlobals = function(key)
			return specEnv[key]
		end,
		updateSnapshots = updateSnapshots == true,
		isCi = isCi == true,
		chaos = chaos,
		onExpectationFailed = function(message)
			lastExpectation = message
		end,
		runYielding = runYielding,
		withUserLine = withUserLine,
		countBackgroundErrors = function()
			return #backgroundErrors
		end,
		takeBackgroundError = takeBackgroundError,
	})
	local api = testRunner.api
	jestGlobals = testRunner.jestGlobals
	local specScript = findInstanceBySourcePath(activeDefaultEnv.game, specPath)

	specEnv = setmetatable({
		script = specScript,
		describe = api.describe,
		test = api.test,
		it = api.it,
		beforeAll = api.beforeAll,
		afterAll = api.afterAll,
		beforeEach = api.beforeEach,
		afterEach = api.afterEach,
		expect = api.expect,
		mock = api.mock,
		arb = api.arb,
		sandbox = sandboxApi,
		typeof = rbxTypeof,
		type = rbxType,
		require = function(target)
			return specSandbox():require(target, specPath, specScript)
		end,
	}, {
		__index = function(_, key)
			local fromTestez = api.testez[key]
			if fromTestez ~= nil then
				return fromTestez
			end
			return specSandbox()._globals[key]
		end,
	})

	local function guardedSpecLoad()
		runYielding(function()
			local fn = host.compileModule(specPath, specSource, specEnv, false)
			local exported = fn()
			if type(exported) == "function" then
				-- The function can come from another spec that this one requires.
				testRunner.shareGlobals(exported)
				exported()
			end
			local message = takeBackgroundError()
			if message then
				error(message, 0)
			end
		end)
	end
	local ok, err
	if host.runGuarded then
		ok, err = host.runGuarded(guardedSpecLoad)
	else
		ok, err = pcall(guardedSpecLoad)
	end

	if not ok then
		return {
			fileError = tostring(err),
			cases = {},
		}
	end

	local cases = testRunner.runAll(filter, bail == true, shuffleSeed)
	return {
		fileError = nil,
		cases = cases,
	}
end

function controller.runBench(benchPath, benchSource, filter, targetTimeMs, fixedIterations)
	local entries = {}
	local suiteStack = {}

	local function registerDescribe(name, fn)
		table.insert(suiteStack, tostring(name))
		local ok, err = pcall(fn)
		table.remove(suiteStack)
		if not ok then
			error(err, 0)
		end
	end

	local function registerBench(name, fn, opts)
		opts = opts or {}
		local suiteCopy = table.clone(suiteStack)
		table.insert(entries, {
			suite = suiteCopy,
			name = tostring(name),
			fn = fn,
			warmup = opts.warmup or 15,
			iterations = opts.iterations,
			timeMs = opts.timeMs or (if opts.time then opts.time * 1000 else nil),
		})
	end

	local benchScript = findInstanceBySourcePath(activeDefaultEnv.game, benchPath)
	local benchEnv = setmetatable({
		script = benchScript,
		describe = registerDescribe,
		bench = registerBench,
		sandbox = sandboxApi,
		typeof = rbxTypeof,
		type = rbxType,
		require = function(target)
			return activeDefaultEnv:require(target, benchPath, benchScript)
		end,
	}, {
		__index = function(_, key)
			return activeDefaultEnv._globals[key]
		end,
	})

	local function guardedBenchLoad()
		local fn = host.compileModule(benchPath, benchSource, benchEnv, false)
		local exported = fn()
		if type(exported) == "function" then
			exported()
		end
	end
	local ok, err
	if host.runGuarded then
		ok, err = host.runGuarded(guardedBenchLoad)
	else
		ok, err = pcall(guardedBenchLoad)
	end

	if not ok then
		return {
			fileError = tostring(err),
			benchmarks = {},
		}
	end

	local results = {}
	local filterLower = if filter and filter ~= "" then string.lower(filter) else nil
	local filterAlts = {}
	if filterLower then
		for alt in string.gmatch(filterLower, "[^|]+") do
			local trimmed = string.match(alt, "^%s*(.-)%s*$")
			if trimmed and trimmed ~= "" then
				table.insert(filterAlts, trimmed)
			end
		end
	end
	local function matchesFilter(haystack)
		if #filterAlts == 0 then
			return true
		end
		local lowered = string.lower(haystack)
		for a = 1, #filterAlts do
			if string.find(lowered, filterAlts[a], 1, true) ~= nil then
				return true
			end
		end
		return false
	end

	for i = 1, #entries do
		local entry = entries[i]
		local fullName = if #entry.suite > 0
			then table.concat(entry.suite, " > ") .. " > " .. entry.name
			else entry.name

		if not matchesFilter(benchPath .. " " .. fullName) then
			continue
		end

		local function runWarmup()
			for _ = 1, entry.warmup do
				raiseBackgroundError(entry.fn)
			end
		end
		local runOk, runErr
		if host.runGuarded then
			runOk, runErr = host.runGuarded(runWarmup)
		else
			runOk, runErr = pcall(runWarmup)
		end

		if not runOk then
			table.insert(results, {
				suite = entry.suite,
				name = entry.name,
				error = tostring(runErr),
				iterations = 0,
				totalUs = 0,
				samplesUs = {},
				allocBytesPerOp = 0,
			})
			continue
		end

		if host.gcCollect then
			host.gcCollect()
		end
		local memBefore = if host.memoryBytes then host.memoryBytes() else 0

		local targetNanos = ((entry.timeMs or targetTimeMs or 200) * 1000000)
		local maxIters = fixedIterations or entry.iterations
		local samplesUs = {}
		local startTotal = host.nowNanos()
		local count = 0

		local iterCap = maxIters or 200000
		local benchErr = nil
		local function runSampleLoop()
			while count < iterCap do
				local t0 = host.nowNanos()
				local stepOk, stepErr = pcall(entry.fn)
				local t1 = host.nowNanos()
				local background = if stepOk then takeBackgroundError() else nil
				if background then
					stepOk, stepErr = false, background
				end
				if not stepOk then
					benchErr = tostring(stepErr)
					break
				end
				count += 1
				if #samplesUs < 5000 then
					table.insert(samplesUs, (t1 - t0) / 1000)
				else
					local slot = (count % 5000) + 1
					samplesUs[slot] = (t1 - t0) / 1000
				end
				if not maxIters and count >= 30 and (t1 - startTotal) >= targetNanos then
					break
				end
			end
		end
		local loopOk, loopErr
		if host.runGuarded then
			loopOk, loopErr = host.runGuarded(runSampleLoop)
		else
			loopOk, loopErr = pcall(runSampleLoop)
		end
		if not loopOk and benchErr == nil then
			benchErr = tostring(loopErr)
		end

		local totalNanos = math.max(1, host.nowNanos() - startTotal)
		local memAfter = if host.memoryBytes then host.memoryBytes() else memBefore
		local allocPerOp = if count > 0 and memAfter > memBefore
			then (memAfter - memBefore) / count
			else 0

		table.insert(results, {
			suite = entry.suite,
			name = entry.name,
			error = benchErr,
			iterations = count,
			totalUs = totalNanos / 1000,
			samplesUs = samplesUs,
			allocBytesPerOp = allocPerOp,
		})
	end

	return {
		fileError = nil,
		benchmarks = results,
	}
end

local function findBootstrapScript(env, explicitPath)
	if explicitPath and explicitPath ~= "" then
		return env:Find(explicitPath)
	end
	local defaultSourceLoader = env:Find("ServerStorage.Source.ServerLoader")
	if defaultSourceLoader and defaultSourceLoader:IsA("LuaSourceContainer") then
		return defaultSourceLoader
	end
	for _, svcName in ipairs({ "ServerStorage", "ServerScriptService" }) do
		local svc = env.game:GetService(svcName)
		local found = svc:FindFirstChild("ServerLoader", true)
		if found and found:IsA("LuaSourceContainer") then
			return found
		end
	end
	return nil
end

local function runCmdrCoroutineUnguarded(env, fn, context, maxVirtualSeconds)
	local finished = false
	local runOk = false
	local runVal = nil

	local co = coroutine.create(function()
		local ok, val = xpcall(function()
			return fn(context)
		end, debug.traceback)
		runOk = ok
		runVal = val
		finished = true
	end)

	local resumeOk, resumeErr = coroutine.resume(co)
	if not resumeOk then
		return false, tostring(resumeErr)
	end

	local pumped = 0
	local stepDt = 0.05
	local limit = maxVirtualSeconds or 20
	while not finished and pumped < limit and coroutine.status(co) ~= "dead" do
		local stepOk, stepErr = pcall(function()
			env._scheduler.stepFrame(stepDt)
		end)
		if not stepOk then
			env._scheduler.cancel(co)
			return false, tostring(stepErr)
		end
		pumped += stepDt
	end

	if not finished then
		env._scheduler.cancel(co)
		return false, "Timed out after " .. tostring(limit) .. "s virtual time (likely awaiting client response or studio-only event)"
	end

	return runOk, runVal
end

local function guarded(fn, ...)
	local args = table.pack(...)
	if host.runGuarded then
		return table.pack(host.runGuarded(function()
			return fn(table.unpack(args, 1, args.n))
		end))
	end
	return table.pack(pcall(fn, table.unpack(args, 1, args.n)))
end

local function runCmdrCoroutine(env, fn, context, maxVirtualSeconds)
	local results = guarded(runCmdrCoroutineUnguarded, env, fn, context, maxVirtualSeconds)
	if not results[1] then
		return false, tostring(results[2])
	end
	return results[2], results[3]
end

local function parseCmdrReport(cmdName, report)
	local cases = {}
	if type(report) ~= "string" then
		table.insert(cases, {
			suite = { cmdName },
			name = "command completed",
			status = "pass",
			durationMs = 0,
			error = nil,
		})
		return cases
	end

	local skipReason = string.match(report, "^[^\n:]+: skipped — ([^\n]*)")
		or string.match(report, "^[^\n:]+: skipped %- ([^\n]*)")
		or string.match(report, "^[^\n:]+: skipped(.*)")
	if skipReason ~= nil then
		table.insert(cases, {
			suite = { cmdName },
			name = if skipReason ~= "" then "skipped: " .. skipReason else "skipped",
			status = "skip",
			durationMs = 0,
			error = nil,
		})
		return cases
	end

	local foundStep = false
	for _, line in ipairs(string.split(report, "\n")) do
		local mark, rest = string.match(line, "^(%u%u%u%u)  (.*)$")
		if (mark == "PASS" or mark == "FAIL") and rest ~= nil then
			foundStep = true
			local label, detail = string.match(rest, "^(.-) — (.*)$")
			if not label then
				label, detail = string.match(rest, "^(.-) %- (.*)$")
			end
			table.insert(cases, {
				suite = { cmdName },
				name = label or rest,
				status = if mark == "PASS" then "pass" else "fail",
				durationMs = 0,
				error = if mark == "FAIL" then (detail or rest) else nil,
			})
		end
	end

	if not foundStep then
		local passedCount, totalCount = string.match(report, "^[^\n]-: (%d+)/(%d+) passed")
		if passedCount ~= nil and totalCount ~= nil and tonumber(passedCount) == tonumber(totalCount) then
			table.insert(cases, {
				suite = { cmdName },
				name = report,
				status = "pass",
				durationMs = 0,
				error = nil,
			})
		else
			table.insert(cases, {
				suite = { cmdName },
				name = "command returned failure",
				status = "fail",
				durationMs = 0,
				error = report,
			})
		end
	end

	return cases
end

function controller.runCmdrBatch(entries, bootstrapPath, filter, bail, shuffleSeed)
	local env = createSandboxEnv(defaultTree)
	env:SetPlaceInfo({ PlaceId = 0, GameId = 0, CreatorId = 9000001 })
	env.DataStore:SimulateLatency(0.02)

	local fileResults = {}
	local bootstrap = findBootstrapScript(env, bootstrapPath)
	if bootstrap then
		local bootResult = guarded(function()
			env:RunScript(bootstrap)
		end)
		local bootOk, bootErr = bootResult[1], bootResult[2]
		if not bootOk then
			for i = 1, #entries do
				table.insert(fileResults, {
					path = entries[i].path,
					durationMs = 0,
					fileError = "Server bootstrap failed: " .. tostring(bootErr),
					cases = {},
				})
			end
			return fileResults
		end
	end

	local executor = env.Players:Add("rbxtest_admin", 9000001)
	executor:SpawnCharacter()
	guarded(function()
		env.Clock:Advance(1.0)
	end)

	local clientBootstrap = env.ReplicatedStorage:FindFirstChild("ClientLoader")
	if not clientBootstrap then
		local sps = env.game:GetService("StarterPlayer"):FindFirstChild("StarterPlayerScripts")
		if sps then
			clientBootstrap = sps:FindFirstChild("ClientLoader")
		end
	end
	if clientBootstrap and clientBootstrap:IsA("LuaSourceContainer") then
		local clientView = env:CreateClient(executor)
		guarded(function()
			local co = coroutine.create(function()
				pcall(function()
					clientView:RunScript(clientBootstrap)
				end)
			end)
			coroutine.resume(co)
			env.Clock:Advance(1.0)
		end)
	end

	local filterLower = if filter and filter ~= "" then string.lower(filter) else nil
	local filterAlts = {}
	if filterLower then
		for alt in string.gmatch(filterLower, "[^|]+") do
			local trimmed = string.match(alt, "^%s*(.-)%s*$")
			if trimmed and trimmed ~= "" then
				table.insert(filterAlts, trimmed)
			end
		end
	end
	local function matchesFilter(haystack)
		if #filterAlts == 0 then
			return true
		end
		local lowered = string.lower(haystack)
		for a = 1, #filterAlts do
			if string.find(lowered, filterAlts[a], 1, true) ~= nil then
				return true
			end
		end
		return false
	end
	local filtered = {}
	for i = 1, #entries do
		local entry = entries[i]
		local cmdName = entry.name
		if entry.defPath then
			local defMod = findInstanceBySourcePath(env.game, entry.defPath)
			if defMod and defMod:IsA("ModuleScript") then
				local okDef, defTbl = pcall(function()
					return env:require(defMod)
				end)
				if okDef and type(defTbl) == "table" and type(defTbl.Name) == "string" then
					cmdName = defTbl.Name
				end
			end
		end
		if matchesFilter(entry.path .. " " .. cmdName) then
			table.insert(filtered, { entry = entry, cmdName = cmdName })
		end
	end

	if shuffleSeed ~= nil then
		local state = bit32.band(math.floor(tonumber(shuffleSeed) or 1), 0xFFFFFFFF)
		if state == 0 then
			state = 0x9E3779B9
		end
		for idx = #filtered, 2, -1 do
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			local swapIdx = 1 + math.floor((state / 4294967296) * idx)
			filtered[idx], filtered[swapIdx] = filtered[swapIdx], filtered[idx]
		end
	end

	local ranCount = 0
	local totalPassed = 0
	local totalFailed = 0
	local totalEntries = #filtered

	if host.onProgress then
		host.onProgress(0, totalEntries, "starting suites...", 0, 0)
	end

	for i = 1, #filtered do
		local entry = filtered[i].entry
		local cmdName = filtered[i].cmdName
		local startSec = host.nowSeconds()

		if executor.Parent == nil then
			executor = env.Players:Add("rbxtest_admin", 9000001)
			executor:SpawnCharacter()
			pcall(function()
				env.Clock:Advance(0.5)
			end)
		end

		local mod = findInstanceBySourcePath(env.game, entry.path)
		if not mod or not mod:IsA("ModuleScript") then
			table.insert(fileResults, {
				path = entry.path,
				durationMs = (host.nowSeconds() - startSec) * 1000,
				fileError = "Cmdr test ModuleScript not mounted in DataModel: " .. entry.path,
				cases = {},
			})
			continue
		end

		local reqOk, cmdFn = pcall(function()
			return env:require(mod)
		end)
		if not reqOk or type(cmdFn) ~= "function" then
			table.insert(fileResults, {
				path = entry.path,
				durationMs = (host.nowSeconds() - startSec) * 1000,
				fileError = if not reqOk
					then tostring(cmdFn)
					else "Cmdr TestServer module did not return a function",
				cases = {},
			})
			continue
		end

		local liveDispatcher = nil
		local gSrc = env._globals._G and env._globals._G.Source
		if type(gSrc) == "table" and type(gSrc.Packages) == "table" and type(gSrc.Packages.Cmdr) == "table" then
			liveDispatcher = gSrc.Packages.Cmdr.Dispatcher
		end

		local replies = {}
		local context = {
			Executor = executor,
			Name = cmdName,
			Dispatcher = liveDispatcher,
			RawArguments = {},
			Arguments = {},
			Reply = function(_, msg)
				table.insert(replies, tostring(msg))
			end,
			SendEvent = function() end,
			BroadcastEvent = function() end,
			GetStore = function()
				return {}
			end,
		}

		local runOk, result = runCmdrCoroutine(env, cmdFn, context, 20)
		local elapsedMs = (host.nowSeconds() - startSec) * 1000

		local cases
		if not runOk then
			cases = {
				{
					suite = { cmdName },
					name = "executed without error",
					status = "fail",
					durationMs = elapsedMs,
					error = tostring(result),
				},
			}
		else
			cases = parseCmdrReport(cmdName, result)
			if #cases > 0 then
				local perCase = elapsedMs / #cases
				for c = 1, #cases do
					cases[c].durationMs = perCase
				end
			end
		end

		table.insert(fileResults, {
			path = entry.path,
			durationMs = elapsedMs,
			fileError = nil,
			cases = cases,
		})

		ranCount += 1
		local failedAny = false
		for c = 1, #cases do
			if cases[c].status == "fail" then
				totalFailed += 1
				failedAny = true
			elseif cases[c].status == "pass" then
				totalPassed += 1
			end
		end
		if host.onProgress then
			host.onProgress(ranCount, totalEntries, cmdName, totalPassed, totalFailed)
		end

		if bail and failedAny then
			break
		end
	end

	return fileResults
end

return controller
