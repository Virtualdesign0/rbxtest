-- Request limits of DataStoreService, MemoryStoreService and MessagingService, from
-- create.roblox.com/docs (December 2026). Roblox does not document how bursts are treated,
-- so a budget starts full and refills evenly. That is lenient: it never invents a throttle.
local QUEUE_SIZE = 30
local KEY_WINDOW_SECONDS = 60
local KEY_KILOBYTES = { Read = 25 * 1024, Write = 4 * 1024 }
local MEMORY_VALUE_BYTES = 32 * 1024

local PER_USER = { Read = 40, Write = 20, List = 2, Remove = 40 }

-- request type -> { pools it needs, highest base limit, highest limit per player }
local REQUEST_TYPES = {
	GetAsync = { { "StandardRead" }, 60, 40 },
	SetIncrementAsync = { { "StandardWrite" }, 60, 40 },
	UpdateAsync = { { "StandardRead", "StandardWrite" } },
	GetSortedAsync = { { "OrderedList" }, 5, 2 },
	SetIncrementSortedAsync = { { "OrderedWrite" }, 30, 5 },
	OnUpdate = { {} },
	ListAsync = { { "StandardList" }, 5, 2 },
	GetVersionAsync = { { "StandardRead" }, 5, 2 },
	RemoveVersionAsync = { { "StandardRemove" }, 5, 2 },
}
for _, family in ipairs({ "Standard", "Ordered" }) do
	for kind in pairs(PER_USER) do
		REQUEST_TYPES[family .. kind] = { { family .. kind }, 10000, 200 }
	end
end

local Limits = {}
Limits.QUEUE_SIZE = QUEUE_SIZE
Limits.MEMORY_VALUE_BYTES = MEMORY_VALUE_BYTES

-- context: now(), players(), playersOn(server), servers(). scale: share of the game-wide
-- limits left for the simulated servers, 1 = all of it.
function Limits.new(context, scale)
	local limits = {}

	-- perMinute is a function because every limit grows with the number of players.
	local function createBudget(perMinute)
		local budget = { left = perMinute(), at = context.now() }
		function budget.refresh()
			local limit = perMinute()
			local now = context.now()
			budget.left = math.min(limit, budget.left + (now - budget.at) * limit / 60)
			budget.at = now
			return budget.left
		end
		function budget.has(amount)
			return budget.refresh() >= amount - 1e-9
		end
		return budget
	end

	local pools = {}
	for _, family in ipairs({ "Standard", "Ordered" }) do
		for kind, perUser in pairs(PER_USER) do
			pools[family .. kind] = createBudget(function()
				return (300 + perUser * context.players()) * scale
			end)
		end
	end

	local memoryUnits = createBudget(function()
		return (1000 + 120 * context.players()) * scale
	end)
	local mostPlayers = 0
	local received = createBudget(function()
		return (400 + 200 * context.servers()) * scale
	end)
	local topicBudgets = {}

	local keyUse = {}
	local function keyWindow(id, access)
		local windowId = access .. "\0" .. id
		local window = keyUse[windowId]
		if window == nil then
			window = { total = 0, first = 1, last = 0, uses = {} }
			keyUse[windowId] = window
		end
		while window.uses[window.first] and window.uses[window.first].at <= context.now() - KEY_WINDOW_SECONDS do
			window.total -= window.uses[window.first].size
			window.uses[window.first] = nil
			window.first += 1
		end
		return window
	end

	local function serverState(server)
		if server.limitState == nil then
			local function perPlayer(base, each)
				return function()
					return base + each * context.playersOn(server)
				end
			end
			server.limitState = {
				configured = {},
				publish = createBudget(perPlayer(600, 240)),
				subscribe = createBudget(perPlayer(240, 0)),
			}
		end
		return server.limitState
	end

	-- cost: { family, access, key?, bytes? }. Returns nil when the request may go, else why not.
	function limits.takeDataStore(server, cost)
		local pool = cost.family .. cost.access
		if cost.key and KEY_KILOBYTES[cost.access] then
			local size = math.max(1, math.ceil((cost.bytes or 0) / 1024))
			local window = keyWindow(cost.key, cost.access)
			if window.total + size > KEY_KILOBYTES[cost.access] then
				return "key", "this key reached its size limit per minute"
			end
			cost.kilobytes = size
		end
		local own = serverState(server).configured[pool]
		if own and not own.has(1) then
			return "budget", "this server used up its " .. pool .. " limit"
		end
		if not pools[pool].has(1) then
			return "budget", "the game used up its " .. pool .. " budget"
		end
		pools[pool].left -= 1
		if own then
			own.left -= 1
		end
		if cost.kilobytes then
			local window = keyWindow(cost.key, cost.access)
			window.last += 1
			window.uses[window.last] = { at = context.now(), size = cost.kilobytes }
			window.total += cost.kilobytes
		end
		return nil
	end

	local function requestTypeName(requestType)
		local name = string.match(tostring(requestType), "[^%.]+$") or ""
		if REQUEST_TYPES[name] == nil then
			error("Expected an Enum.DataStoreRequestType, got " .. tostring(requestType), 3)
		end
		return name
	end

	function limits.budgetFor(server, requestType)
		local name = requestTypeName(requestType)
		-- Documented: this one always answers 0.
		if name == "OrderedList" or name == "OnUpdate" then
			return 0
		end
		local left = math.huge
		for _, pool in ipairs(REQUEST_TYPES[name][1]) do
			left = math.min(left, pools[pool].refresh())
			local own = serverState(server).configured[pool]
			if own then
				left = math.min(left, own.refresh())
			end
		end
		return math.max(0, math.floor(left))
	end

	function limits.configure(server, requestType, base, perPlayer)
		local name = requestTypeName(requestType)
		local info = REQUEST_TYPES[name]
		if info[2] == nil then
			error("SetRateLimitForRequestType does not accept " .. name, 3)
		end
		local function check(value, highest, label)
			if type(value) ~= "number" or value < 0 or value > highest then
				error(string.format("%s for %s must be from 0 to %d", label, name, highest), 4)
			end
		end
		check(base, info[2], "baseLimit")
		check(perPlayer, info[3], "perPlayerLimit")
		serverState(server).configured[info[1][1]] = createBudget(function()
			return base + perPlayer * context.playersOn(server)
		end)
	end

	function limits.hasMemoryUnits()
		return memoryUnits.has(1)
	end
	function limits.useMemoryUnits(amount)
		memoryUnits.left -= amount
	end
	function limits.memoryBytes()
		-- Roblox keeps the higher quota for days after players leave.
		mostPlayers = math.max(mostPlayers, context.players())
		return (64 + 1.2 * mostPlayers) * 1024 * scale
	end

	function limits.takePublish(server)
		local budget = serverState(server).publish
		if not budget.has(1) then
			return false
		end
		budget.left -= 1
		return true
	end
	function limits.takeSubscribe(server, open)
		local budget = serverState(server).subscribe
		if not budget.has(1) or open >= 20 + 8 * context.playersOn(server) then
			return false
		end
		budget.left -= 1
		return true
	end
	function limits.takeDelivery(topic)
		topicBudgets[topic] = topicBudgets[topic]
			or createBudget(function()
				return (40 + 80 * context.servers()) * scale
			end)
		local budget = topicBudgets[topic]
		if not budget.has(1) or not received.has(1) then
			return false
		end
		budget.left -= 1
		received.left -= 1
		return true
	end

	return limits
end

return function()
	return Limits
end
