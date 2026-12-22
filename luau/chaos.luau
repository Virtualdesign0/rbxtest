-- Chaos tests: many simulated servers share one fake cloud while servers crash, players hop
-- and requests fail. Every scenario comes from one seed, so any failure can be replayed.
return function(host, Cloud, Limits, bridge)
	local describeValue = Cloud.describeValue

	local DEFAULT_RUNS = 200
	local MAX_SHRINK_RUNS = 400
	local SETTLE_SECONDS = 60
	local CHECK_TIMEOUT_SECONDS = 900
	local CLOSE_BUDGET_SECONDS = 30
	-- Servers tick quickly while something happens and slowly while they only wait.
	local FRAME_SECONDS = 0.1
	local IDLE_FRAME_SECONDS = 1
	local BUSY_SECONDS = 5
	-- A callback that was seen reading the old value this often is not probed again.
	local TRUST_AFTER = 3
	local MAX_PROBES_PER_SCENARIO = 20

	-- Chance per request (or per scenario step for crash and shutdown).
	local DEFAULT_FAULTS = {
		errors = 0.04,
		lostReplies = 0.03,
		slow = 0.05,
		lostMessages = 0.1,
		crashDuringSave = 0.01,
		crash = 0.06,
		shutdown = 0.05,
	}

	local function hash(text)
		local h = 2166136261
		for i = 1, #text do
			h = bit32.bxor(h, string.byte(text, i))
			h = bit32.band(h * 403 + bit32.lshift(h, 24), 0xFFFFFFFF)
		end
		return h
	end

	local function createRng(key)
		local state = hash(key)
		if state == 0 then
			state = 0x6D2B79F5
		end
		local function nextValue()
			state = bit32.bxor(state, bit32.lshift(state, 13))
			state = bit32.bxor(state, bit32.rshift(state, 17))
			state = bit32.bxor(state, bit32.lshift(state, 5))
			return state / 4294967296
		end
		for _ = 1, 4 do
			nextValue()
		end
		return nextValue
	end

	local function between(rng, low, high)
		return low + (high - low) * rng()
	end

	local function sortedKeys(t)
		local keys = {}
		for k in pairs(t) do
			table.insert(keys, k)
		end
		table.sort(keys)
		return keys
	end

	local function resolveFaults(custom)
		local out = table.clone(DEFAULT_FAULTS)
		if custom == false then
			for name in pairs(out) do
				out[name] = 0
			end
		elseif custom ~= nil then
			assert(type(custom) == "table", "faults must be a table like { crash = false } or false for no faults")
			for name, value in pairs(custom) do
				assert(
					DEFAULT_FAULTS[name] ~= nil,
					"Unknown fault '"
						.. tostring(name)
						.. "'. Use one of: "
						.. table.concat(sortedKeys(DEFAULT_FAULTS), ", ")
				)
				if value == false then
					out[name] = 0
				elseif type(value) == "number" then
					assert(value >= 0 and value <= 1, "faults." .. name .. " must be a chance from 0 to 1")
					out[name] = value
				else
					assert(value == true, "faults." .. name .. " must be true, false or a chance from 0 to 1")
				end
			end
		end
		return out
	end

	----------------------------------------------------------------------------------------
	-- World: servers, players and the cloud of one scenario
	----------------------------------------------------------------------------------------

	local World = {}
	World.__index = World

	-- control.forced: nil = roll faults from the seed, { [request id] = fault } = exactly these
	local function createWorldObject(seed, faults, control)
		local world = bridge.createWorld()
		world.frame = FRAME_SECONDS
		world.serversOnly = true
		local busyUntil = 0
		world.pickFrame = function(now)
			return if now < busyUntil then FRAME_SECONDS else IDLE_FRAME_SECONDS
		end
		local self = setmetatable({
			seed = seed,
			model = {},
			players = {},
			crashes = 0,
			_world = world,
			_faults = faults,
			_forced = control.forced,
			_fired = {},
			_firedCount = 0,
			_calm = control.calm == true,
			_steady = control.steady == true,
			_record = control.record == true,
			_timeline = {},
			_servers = {},
			_names = {},
			_where = {},
			_requestCounts = {},
			_failure = nil,
			_probes = control.probes,
			_probeCounts = {},
			_cleared = nil,
			_problems = {},
			_lostUpdates = control.lostUpdates ~= false,
			_trackCoverage = control.trackCoverage == true,
			_touch = function()
				busyUntil = world.now + BUSY_SECONDS
				world.frame = FRAME_SECONDS
			end,
		}, World)
		self._scheduler = bridge.createScheduler(world, { onError = function(err)
			error(err, 0)
		end })

		local limits = nil
		if control.limits ~= false then
			limits = Limits.new({
				now = function()
					return world.now
				end,
				players = function()
					local count = 0
					for _ in pairs(self._where) do
						count += 1
					end
					return count
				end,
				playersOn = function(server)
					local count = 0
					for _, place in pairs(self._where) do
						count += if place.server == server then 1 else 0
					end
					return count
				end,
				servers = function()
					local count = 0
					for _, server in ipairs(self._servers) do
						count += if server.owner.dead then 0 else 1
					end
					return count
				end,
			}, if type(control.limits) == "number" then control.limits else 1)
		end

		self._cloud = Cloud.new({
			scheduler = self._scheduler,
			limits = limits,
			shouldProbe = function(server, label, callback)
				return self:_shouldProbe(server, label, callback)
			end,
			cleared = function(probe, readsOld)
				probe.readsOld = readsOld
				self._cleared = probe
			end,
			decide = function(server, kind, label, isWrite)
				return self:_decide(server, kind, label, isWrite)
			end,
			log = function(server, text)
				self:_log(server, text)
			end,
			lostUpdate = function(server, details)
				self:_reportLostUpdate(server, details)
			end,
			lostKey = function(server, details)
				self:_reportLostKey(server, details)
			end,
			crash = function(server, reason)
				self:_kill(server, "CRASHES " .. reason)
			end,
		})
		return self
	end

	function World:_log(server, text)
		if not self._record or self._timelineClosed then
			return
		end
		table.insert(self._timeline, { at = self._world.now, server = server and server.name or "", text = text })
		-- The failure is found while a request is applied, just before that request is logged.
		self._timelineClosed = self._failure ~= nil
	end

	function World:_fail(kind, message)
		if self._failure == nil then
			self._failure = { kind = kind, message = message }
			self._timelineClosed = kind == "check"
		end
	end

	-- The fate of a request depends on the seed and on which request of its server it is,
	-- so removing an unrelated step while shrinking does not reshuffle everything else.
	function World:_decide(server, kind, label, isWrite)
		self._touch()
		local base = server.name .. "|" .. kind .. "|" .. label
		local count = (self._requestCounts[base] or 0) + 1
		self._requestCounts[base] = count
		local id = base .. "|" .. count
		local rng = createRng(self.seed .. "|" .. id)
		local uplink, downlink = between(rng, 0.03, 0.25), between(rng, 0.02, 0.15)
		if self._steady then
			uplink, downlink = 0.1, 0.05
		end

		-- mishap: what goes wrong with this request, for example "rejected" or "slow rejected".
		local slowRoll, slowBy, roll = rng(), between(rng, 0.5, 4), rng()
		local mishap = nil
		if self._calm then
			mishap = nil
		elseif self._forced ~= nil then
			mishap = self._forced[id]
		else
			local faults = self._faults
			local fault = nil
			if kind == "Message" then
				fault = if roll < faults.lostMessages then "lostMessage" else nil
			elseif roll < faults.errors then
				fault = "rejected"
			elseif isWrite and roll < faults.errors + faults.lostReplies then
				fault = "lostReply"
			elseif isWrite and roll < faults.errors + faults.lostReplies + faults.crashDuringSave then
				fault = "crashed"
			end
			if slowRoll < faults.slow then
				fault = if fault then "slow " .. fault else "slow"
			end
			mishap = fault
		end
		local fault = mishap
		if mishap ~= nil then
			self._fired[id] = mishap
			self._firedCount += 1
			if string.sub(mishap, 1, 4) == "slow" then
				uplink = if self._steady then 3 else slowBy
				fault = if mishap == "slow" then nil else string.sub(mishap, 6)
			end
		end
		return { uplink = uplink, downlink = downlink, fault = fault }
	end

	-- Probing calls user code extra times, which can change what the scenario does next. So a
	-- probe either ends the scenario as a failure, or the scenario restarts without that probe.
	function World:_shouldProbe(server, label, callback)
		local probes = self._probes
		if not self._lostUpdates or probes == nil or self._failure or self._cleared then
			return nil
		end
		local base = server.name .. "|" .. label
		self._probeCounts[base] = (self._probeCounts[base] or 0) + 1
		local id = base .. "|" .. self._probeCounts[base]
		local source, line = debug.info(callback, "sl")
		local place = tostring(source) .. ":" .. tostring(line) .. "|" .. string.match(label, "^[^/]*")
		if probes.skip[id] or (probes.trusted[place] or 0) >= TRUST_AFTER then
			return nil
		end
		return { id = id, place = place }
	end

	function World:_reportLostUpdate(server, d)
		if not self._lostUpdates then
			return
		end
		self:_fail(
			"lostUpdate",
			string.format(
				"%s overwrote a save it never saw\n  Key: %s/%s\n  %s last saw %s\n  %s then saved %s   <- lost\n  %s wrote %s with %s",
				server.name,
				d.store,
				d.key,
				server.name,
				describeValue(d.seen),
				d.lostWriter,
				describeValue(d.lost),
				server.name,
				describeValue(d.written),
				d.kind
			)
		)
	end

	function World:_reportLostKey(server, d)
		if not self._lostUpdates then
			return
		end
		self:_fail(
			"lostKey",
			string.format(
				"%s saved a table that a data store cannot keep\n  Key: %s/%s\n  %s is lost: next to a list part, only the list is stored\n  %s wrote it with %s",
				server.name,
				d.store,
				d.key,
				d.path,
				server.name,
				d.kind
			)
		)
	end

	function World:_onServerError(server, err)
		if server.owner.dead then
			return
		end
		local expectation = bridge.lastExpectation()
		if expectation ~= nil and string.find(err, expectation, 1, true) ~= nil then
			self:_log(server, "check failed: " .. err)
			self:_fail("check", err)
			return
		end
		self:_log(server, "uncaught error: " .. err)
		if #self._problems < 5 and table.find(self._problems, err) == nil then
			table.insert(self._problems, err)
		end
	end

	function World:StartServer(slot, start)
		slot = slot or "A"
		local count = (self._names[slot] or 0) + 1
		self._names[slot] = count
		local name = "Server " .. slot .. (if count > 1 then tostring(count) else "")
		local server = {
			name = name,
			slot = slot,
			owner = { dead = false, trackCoverage = self._trackCoverage },
			keyArrival = {},
			queues = {},
			seen = {},
			closing = false,
		}
		server.owner.server = server
		server.owner.onError = function(err)
			self:_onServerError(server, err)
		end
		local env = bridge.createServerEnv(self._world, server.owner)
		server.env = env
		server.owner.env = env
		server.scheduler = env._scheduler
		env.Name = name

		local rng = createRng(self.seed .. "|random|" .. name)
		local globals = env._globals
		local serverMath = table.clone(math)
		serverMath.randomseed = function() end
		serverMath.random = function(low, high)
			local roll = rng()
			if low == nil then
				return roll
			end
			local from, to = if high == nil then 1 else low, if high == nil then low else high
			return from + math.floor(roll * (to - from + 1))
		end
		globals.math = serverMath
		local baseRandom = globals.Random
		globals.Random = {
			new = function(randomSeed)
				return baseRandom.new(if randomSeed == nil then math.floor(rng() * 4294967295) else randomSeed)
			end,
		}
		globals.print = function() end
		globals.warn = function(...)
			if self._record then
				local parts = table.pack(...)
				for i = 1, parts.n do
					parts[i] = tostring(parts[i])
				end
				self:_log(server, "warn: " .. string.sub(string.gsub(table.concat(parts, " "), "%s+", " "), 1, 120))
			end
		end

		local http = rawget(env.HttpService, "_state").extras
		http.GenerateGUID = function(_, wrapBraces)
			local id = string.format(
				"%08x-%04x-4%03x-a%03x-%06x%06x",
				math.floor(rng() * 4294967295),
				math.floor(rng() * 65535),
				math.floor(rng() * 4095),
				math.floor(rng() * 4095),
				math.floor(rng() * 16777215),
				math.floor(rng() * 16777215)
			)
			return if wrapBraces == false then id else "{" .. id .. "}"
		end
		rawget(env.RunService, "_state").extras.IsStudio = function()
			return false
		end
		env:SetPlaceInfo({ PlaceId = 1, GameId = 1, JobId = "job-" .. string.gsub(string.lower(name), " ", "-") })
		self._cloud.connect(server, env)

		table.insert(self._servers, server)
		self:_log(server, "starts")
		if start ~= nil then
			server.scheduler.spawn(start, env, self)
		else
			local service = env.ServerScriptService
			for _, child in ipairs(service:GetDescendants()) do
				if child.ClassName == "Script" and child.Disabled ~= true and child.Enabled ~= false then
					server.scheduler.spawn(function()
						env:RunScript(child)
					end)
				end
			end
		end
		return server
	end

	function World:_kill(server, text)
		if server.owner.dead then
			return
		end
		self:_log(server, text)
		self.crashes += 1
		self:_discard(server)
	end

	function World:_discard(server)
		server.owner.dead = true
		for userId, place in pairs(self._where) do
			if place.server == server then
				self._where[userId] = nil
			end
		end
	end

	function World:_liveServer(slot)
		for i = #self._servers, 1, -1 do
			local server = self._servers[i]
			if server.slot == slot and not server.owner.dead and not server.closing then
				return server
			end
		end
		return nil
	end

	function World:Join(userId, server)
		if server.owner.dead or server.closing or self._where[userId] ~= nil then
			return nil
		end
		self:_log(server, "Player" .. userId .. " joins")
		local player = server.env.Players:Add("Player" .. userId, userId)
		self._where[userId] = { server = server, player = player }
		return player
	end

	function World:Leave(userId, reason)
		local place = self._where[userId]
		if place == nil then
			return
		end
		self:_log(place.server, "Player" .. userId .. " " .. (reason or "leaves"))
		self._where[userId] = nil
		place.server.env.Players:Remove(place.player)
	end

	function World:Crash(server)
		self:_kill(server, "CRASHES (no PlayerRemoving, no BindToClose)")
	end

	-- A normal shutdown: BindToClose handlers and PlayerRemoving run, 30 seconds at most.
	function World:Shutdown(server)
		if server.owner.dead or server.closing then
			return
		end
		self:_log(server, "shuts down")
		server.closing = true
		local threads = server.env.game:_StartClosing()
		for _, userId in ipairs(sortedKeys(self._where)) do
			if self._where[userId].server == server then
				self:Leave(userId, "is disconnected")
			end
		end
		local deadline = self._world.now + CLOSE_BUDGET_SECONDS
		self._scheduler.spawn(function()
			while not server.owner.dead do
				local busy = false
				for i = 1, #threads do
					busy = busy or coroutine.status(threads[i]) ~= "dead"
				end
				if not busy then
					break
				elseif self._world.now >= deadline then
					self:_log(server, "is killed: BindToClose took longer than 30 s")
					break
				end
				self._scheduler.wait(FRAME_SECONDS)
			end
			if not server.owner.dead then
				self:_log(server, "is gone")
				self:_discard(server)
			end
		end)
	end

	function World:Run(server, fn, ...)
		if not server.owner.dead then
			return server.scheduler.spawn(fn, ...)
		end
		return nil
	end

	function World:Advance(seconds)
		self._scheduler.advance(seconds)
	end

	function World:Now()
		return self._world.now
	end

	function World:Saved(store, key, scope)
		return self._cloud.saved(store, key, scope)
	end

	function World:Seed(store, key, value, scope)
		self._cloud.seed(store, key, value, scope)
	end

	function World:Fail(message)
		error("Chaos check failed: " .. tostring(message), 2)
	end

	-- Yields inside a server until condition() is truthy.
	function World:WaitUntil(condition, timeout)
		local current = self._world.current
		assert(current ~= nil and current.env ~= nil, "world:WaitUntil can only be used inside start, actions or check")
		local deadline = self._world.now + (timeout or 300)
		while true do
			local value = condition()
			if value then
				return value
			end
			if self._world.now >= deadline then
				error("world:WaitUntil gave up after " .. tostring(timeout or 300) .. " s", 2)
			end
			current.env.task.wait()
		end
	end

	function World:Timeline(limit)
		local lines = {}
		local first = 1
		if limit and #self._timeline > limit then
			first = #self._timeline - limit + 1
			table.insert(lines, string.format("  ... %d earlier lines", first - 1))
		end
		local width = 0
		for i = first, #self._timeline do
			width = math.max(width, #self._timeline[i].server)
		end
		for i = first, #self._timeline do
			local e = self._timeline[i]
			table.insert(lines, string.format("%8.1fs  %-" .. width .. "s  %s", e.at, e.server, e.text))
		end
		if self._failure then
			table.insert(lines, string.rep(" ", 11) .. "^ " .. string.match(self._failure.message, "^[^\n]*"))
		end
		return table.concat(lines, "\n")
	end

	----------------------------------------------------------------------------------------
	-- Scenario: a list of steps made from the seed
	----------------------------------------------------------------------------------------

	local function createPlan(seed, options, faults)
		local rng = createRng(seed .. "|plan")
		local steps = {}
		local at = 0
		local online = {}
		local actions = sortedKeys(options.actions or {})
		local slots = {}
		for i = 1, options.servers do
			slots[i] = string.char(64 + i)
		end
		local function pick(list)
			return list[1 + math.floor(rng() * #list)]
		end
		local function otherSlot(slot)
			if #slots == 1 then
				return slot
			end
			local choice = pick(slots)
			while choice == slot do
				choice = pick(slots)
			end
			return choice
		end

		for _ = 1, options.steps do
			local gap = rng()
			if gap < 0.7 then
				at += between(rng, 0.2, 3)
			elseif gap < 0.95 then
				at += between(rng, 3, 20)
			else
				at += between(rng, 60, 400)
			end
			local userId = 1 + math.floor(rng() * options.players)
			local slot = online[userId]
			local roll = rng()
			if slot == nil then
				slot = pick(slots)
				online[userId] = slot
				table.insert(steps, { at = at, kind = "join", userId = userId, slot = slot })
			elseif roll < faults.crash then
				table.insert(steps, { at = at, kind = "crash", slot = slot })
				for id, place in pairs(online) do
					if place == slot then
						online[id] = nil
					end
				end
			elseif roll < faults.crash + faults.shutdown then
				table.insert(steps, { at = at, kind = "shutdown", slot = slot })
				for id, place in pairs(online) do
					if place == slot then
						online[id] = nil
					end
				end
			elseif roll < 0.35 or #actions == 0 then
				local target = otherSlot(slot)
				online[userId] = target
				table.insert(steps, { at = at, kind = "hop", userId = userId, slot = target, delay = between(rng, 0.2, 3) })
			elseif roll < 0.45 then
				online[userId] = nil
				table.insert(steps, { at = at, kind = "leave", userId = userId })
			else
				table.insert(steps, { at = at, kind = "action", userId = userId, action = pick(actions) })
			end
		end
		return steps
	end

	local function runScenarioOnce(seed, options, faults, control)
		control.lostUpdates = options.lostUpdates
		local self = createWorldObject(seed, faults, control)
		local steps = control.steps
		bridge.enter(self._world)

		local function serverFor(slot)
			return self:_liveServer(slot) or self:StartServer(slot, options.start)
		end
		local function runUntil(target)
			if target > self._world.now then
				self:Advance(target - self._world.now)
			end
		end

		local ok, err = pcall(function()
			for _, step in ipairs(steps) do
				runUntil(step.at)
				self._touch()
				if self._failure or self._cleared then
					return
				end
				if step.kind == "join" then
					if self._where[step.userId] == nil then
						self:Join(step.userId, serverFor(step.slot))
					end
				elseif step.kind == "leave" then
					self:Leave(step.userId)
				elseif step.kind == "hop" then
					self:Leave(step.userId, "teleports to Server " .. step.slot)
					self:Advance(step.delay)
					if self._where[step.userId] == nil then
						self:Join(step.userId, serverFor(step.slot))
					end
				elseif step.kind == "crash" or step.kind == "shutdown" then
					local server = self:_liveServer(step.slot)
					if server and step.kind == "crash" then
						self:Crash(server)
					elseif server then
						self:Shutdown(server)
					end
				elseif step.kind == "action" then
					local place = self._where[step.userId]
					if place ~= nil then
						self:_log(place.server, "Player" .. step.userId .. " does: " .. step.action)
						self:Run(place.server, options.actions[step.action], place.player, place.server.env, self)
					end
				end
			end
			self:Advance(2)
			if self._failure or self._cleared then
				return
			end

			-- Calm down: no more faults, everybody leaves, every server closes normally.
			self:_log(nil, "--- calm: no more faults, everyone leaves ---")
			self._calm = true
			self._touch()
			for _, userId in ipairs(sortedKeys(self._where)) do
				self:Leave(userId)
			end
			self:Advance(5)
			for _, server in ipairs(table.clone(self._servers)) do
				self:Shutdown(server)
			end
			self:Advance(options.settle)
			if self._failure or self._cleared then
				return
			end

			if options.check ~= nil then
				local final = self:StartServer("Final", options.start)
				self:Advance(1)
				self.server = final.env
				for userId = 1, options.players do
					table.insert(self.players, self:Join(userId, final))
				end
				self:Advance(1)
				local finished = false
				self:Run(final, function()
					local checkOk, checkErr = pcall(options.check, self)
					finished = true
					if not checkOk then
						self:_fail("check", tostring(checkErr))
					end
				end)
				local waited = 0
				while not finished and self._failure == nil and self._cleared == nil and waited < CHECK_TIMEOUT_SECONDS do
					self:Advance(1)
					waited += 1
				end
				if not finished and self._cleared == nil then
					self:_fail(
						"check",
						"The check never finished: it was still waiting after "
							.. CHECK_TIMEOUT_SECONDS
							.. " virtual seconds on a healthy server"
					)
				end
			end
		end)
		bridge.leave()
		if not ok then
			error(err, 0)
		end
		return self
	end

	-- Runs one scenario and returns its world. world._failure is set when something broke.
	local function runScenario(seed, options, faults, control)
		control.limits = if control.fullLimits and options.limits ~= false then 1 else options.limits
		local skip = {}
		for attempt = 1, MAX_PROBES_PER_SCENARIO + 1 do
			control.probes = if attempt <= MAX_PROBES_PER_SCENARIO
				then { skip = skip, trusted = options.trustedCallbacks }
				else nil
			local world = runScenarioOnce(seed, options, faults, control)
			if world._cleared == nil then
				return world
			end
			local probe = world._cleared
			skip[probe.id] = true
			-- Frozen while shrinking, so that every run there follows the same rules.
			if control.scanning and probe.readsOld then
				options.trustedCallbacks[probe.place] = (options.trustedCallbacks[probe.place] or 0) + 1
			end
		end
		error("unreachable: the last attempt never probes", 0)
	end

	----------------------------------------------------------------------------------------
	-- Shrinking: drop steps and faults while the same kind of failure still happens
	----------------------------------------------------------------------------------------

	local function shrink(seed, options, faults, steps, failed)
		local attempts = 0
		local best = { steps = steps, forced = failed._fired, steady = false }
		local kind = failed._failure.kind

		local function try(change)
			if attempts >= options.maxShrinks then
				return false
			end
			attempts += 1
			local candidate = {
				steps = change.steps or best.steps,
				forced = change.forced or best.forced,
				steady = change.steady or best.steady,
			}
			local world = runScenario(seed, options, faults, table.clone(candidate))
			if world._failure == nil or world._failure.kind ~= kind then
				return false
			end
			candidate.forced = world._fired
			best = candidate
			return true
		end

		-- Dropping a step can turn "the 5th save fails" into "the 4th save fails".
		local function tryWithEarlierFaults(fewerSteps)
			if try({ steps = fewerSteps }) then
				return true
			end
			for _, id in ipairs(sortedKeys(best.forced)) do
				local base, count = string.match(id, "^(.*|)(%d+)$")
				for earlier = tonumber(count) - 1, math.max(1, tonumber(count) - 2), -1 do
					local moved = table.clone(best.forced)
					moved[id] = nil
					moved[base .. earlier] = best.forced[id]
					if try({ steps = fewerSteps, forced = moved }) then
						return true
					end
				end
			end
			return false
		end

		local function withShortPauses(limit)
			local packed = {}
			local at, previous, changed = 0, 0, false
			for i, step in ipairs(best.steps) do
				local pause = math.min(step.at - previous, limit)
				previous = step.at
				at += pause
				packed[i] = table.clone(step)
				packed[i].at = at
				if step.delay then
					packed[i].delay = math.min(step.delay, limit)
				end
				changed = changed or math.abs(step.at - at) > 1e-6
			end
			return if changed then packed else nil
		end

		if not try({}) then
			return nil
		end

		local improved = true
		while improved and attempts < options.maxShrinks do
			improved = false
			if next(best.forced) ~= nil and try({ forced = {} }) then
				improved = true
			end
			local size = math.max(1, math.floor(#best.steps / 2))
			while size >= 1 do
				local index = 1
				while index <= #best.steps do
					local fewer = {}
					for i, step in ipairs(best.steps) do
						if i < index or i >= index + size then
							table.insert(fewer, step)
						end
					end
					if tryWithEarlierFaults(fewer) then
						improved = true
					else
						index += size
					end
				end
				size = if size == 1 then 0 else math.floor(size / 2)
			end
			for _, id in ipairs(sortedKeys(best.forced)) do
				local fewer = table.clone(best.forced)
				fewer[id] = nil
				if best.forced[id] and try({ forced = fewer }) then
					improved = true
				end
			end
			for _, limit in ipairs({ 0.5, 2 }) do
				local packed = withShortPauses(limit)
				if packed and try({ steps = packed }) then
					improved = true
					break
				end
			end
			if not best.steady and try({ steady = true }) then
				improved = true
			end
		end
		return best
	end

	local function readOptions(name, raw)
		assert(type(raw) == "table", "test.chaos(name, options) expects an options table")
		local known = {
			servers = "number", players = "number", steps = "number", runs = "number", seed = "number",
			settle = "number", maxShrinks = "number", lostUpdates = "boolean", start = "function",
			check = "function", actions = "table", faults = "any", limits = "any",
		}
		for key, value in pairs(raw) do
			local expected = known[key]
			assert(expected ~= nil, "test.chaos: unknown option '" .. tostring(key) .. "'")
			assert(
				expected == "any" or type(value) == expected,
				"test.chaos: option '" .. key .. "' must be a " .. expected
			)
		end
		if raw.limits ~= nil and type(raw.limits) ~= "boolean" then
			assert(
				type(raw.limits) == "number" and raw.limits > 0 and raw.limits <= 100,
				"test.chaos: limits must be true, false or a share such as 0.1"
			)
		end
		local function whole(key, default, low, high)
			local value = math.floor(raw[key] or default)
			assert(value >= low and value <= high, string.format("test.chaos: %s must be from %d to %d", key, low, high))
			return value
		end
		for key, fn in pairs(raw.actions or {}) do
			assert(
				type(key) == "string" and type(fn) == "function",
				"test.chaos: actions must look like { buySword = function(player, server, world) ... end }"
			)
		end
		return {
			name = name,
			servers = whole("servers", 2, 1, 20),
			players = whole("players", 2, 1, 100),
			steps = whole("steps", 20, 1, 1000),
			runs = whole("runs", DEFAULT_RUNS, 1, 1000000),
			maxShrinks = whole("maxShrinks", MAX_SHRINK_RUNS, 0, 10000),
			settle = whole("settle", SETTLE_SECONDS, 0, 3600),
			seed = raw.seed and whole("seed", 0, 0, 4294967295),
			lostUpdates = raw.lostUpdates,
			limits = if raw.limits == nil then true else raw.limits,
			trustedCallbacks = {},
			start = raw.start,
			check = raw.check,
			actions = raw.actions or {},
		}
	end

	local Chaos = {}

	function Chaos.run(name, raw, guard)
		local options = readOptions(name, raw)
		local faults = resolveFaults(raw.faults)

		local function scenario(seed, control)
			local ok, result = guard(function()
				return runScenario(seed, options, faults, control)
			end)
			if not ok then
				bridge.leave()
				error(string.format("Scenario with seed %d stopped: %s", seed, tostring(result)), 0)
			end
			return result
		end

		-- Same kind of play without any fault. If this fails, the problem is not the chaos.
		local none = resolveFaults(false)
		local calmSeed = options.seed or 1
		local calmSteps = createPlan(calmSeed, options, none)
		local calm = scenario(calmSeed, { steps = calmSteps, calm = true, fullLimits = true, scanning = true, record = true, trackCoverage = true })
		if #calm._problems > 0 and calm._failure == nil then
			error(
				"Your code already errors with no faults at all: "
					.. table.concat(calm._problems, "\n")
					.. "\nHint: fix this first, it is not caused by a crash or a failed request",
				0
			)
		end

		local requests = calm._cloud.requests
		local first = options.seed or 1
		local last = if options.seed then options.seed else options.runs
		local failed, failedSteps, failedSeed = nil, nil, nil
		for seed = first, last do
			local steps = createPlan(seed, options, faults)
			local world = scenario(seed, { steps = steps, scanning = true, trackCoverage = seed - first < 20 })
			requests += world._cloud.requests
			if world._failure ~= nil then
				failed, failedSteps, failedSeed = world, steps, seed
				break
			end
			if seed % 50 == 0 and host.gcCollect then
				host.gcCollect()
			end
		end

		if requests == 0 then
			error(
				"No server ever used DataStoreService, MemoryStoreService or MessagingService, so this test checked nothing. Does 'start' run your data code?",
				0
			)
		end
		if failed == nil then
			return { runs = last - first + 1, requests = requests }
		end

		local ok, best = guard(function()
			return shrink(failedSeed, options, faults, failedSteps, failed)
		end)
		if not ok then
			bridge.leave()
			best = nil
		end
		local note = ""
		if best == nil then
			best = { steps = failedSteps, forced = nil, steady = false }
			note = ". It did not repeat with the same seed, so something in the code is not deterministic"
		end
		local shown = scenario(failedSeed, {
			steps = best.steps,
			forced = best.forced,
			steady = best.steady,
			record = true,
		})
		local failure = shown._failure or failed._failure
		error(
			string.format(
				"%s\nChaos report:\n%s\nTimeline (%d of %d steps left after shrinking, %d fault(s)):\n%s\nHint: found in scenario %d of %d, add seed = %d to the options to replay it%s",
				string.match(failure.message, "^[^\n]*"),
				string.match(failure.message, "\n(.*)$") or "",
				#best.steps,
				#failedSteps,
				shown._firedCount,
				shown:Timeline(60),
				failedSeed - first + 1,
				last - first + 1,
				failedSeed,
				note
			),
			0
		)
	end

	return Chaos
end
