-- Shared cloud for simulated servers: DataStoreService, MemoryStoreService and MessagingService.
--
-- A request has three moments: it leaves the server, the cloud applies it, the reply arrives.
-- The cloud applies a request even if the server that sent it has died in the meantime, and a
-- reply can be lost after the write was applied. Roblox documents both for UpdateAsync.
return function(host, Limits)
	local GET_CACHE_SECONDS = 4
	local MAX_VALUE_BYTES = 4194304
	local MAX_MESSAGE_BYTES = 1024
	local EPOCH = 1700000000

	local function copyBuffer(from)
		local copy = buffer.create(buffer.len(from))
		buffer.copy(copy, 0, from)
		return copy
	end

	local function deepClone(val)
		if type(val) == "buffer" then
			return copyBuffer(val)
		elseif type(val) ~= "table" then
			return val
		end
		local copy = {}
		for k, v in pairs(val) do
			copy[k] = deepClone(v)
		end
		return copy
	end

	local function sameValue(a, b)
		if a == b then
			return true
		end
		if type(a) ~= "table" or type(b) ~= "table" then
			return false
		end
		for k, v in pairs(a) do
			if not sameValue(v, b[k]) then
				return false
			end
		end
		for k in pairs(b) do
			if a[k] == nil then
				return false
			end
		end
		return true
	end

	local function describeValue(val, limit)
		local budget = limit or 70
		local function write(v, depth)
			if type(v) == "string" then
				return string.format("%q", v)
			elseif type(v) ~= "table" then
				return tostring(v)
			elseif depth > 4 then
				return "{...}"
			end
			local parts = {}
			if #v > 0 then
				for i = 1, #v do
					table.insert(parts, write(v[i], depth + 1))
				end
			else
				local keys = {}
				for k in pairs(v) do
					table.insert(keys, k)
				end
				table.sort(keys, function(x, y)
					return tostring(x) < tostring(y)
				end)
				for i = 1, #keys do
					table.insert(parts, tostring(keys[i]) .. "=" .. write(v[keys[i]], depth + 1))
				end
			end
			return "{" .. table.concat(parts, ", ") .. "}"
		end
		local text = string.gsub(write(val, 0), "%c", " ")
		if #text > budget then
			return string.sub(text, 1, budget - 3) .. "..."
		end
		return text
	end

	-- "coins 0 -> 10, level 1 -> 2": what a write changed, which is all a reader needs.
	local function describeChange(old, new)
		if type(old) ~= "table" or type(new) ~= "table" then
			return "<- " .. describeValue(new)
		end
		local changes = {}
		local function walk(a, b, path)
			local keys, known = {}, {}
			for _, side in ipairs({ a, b }) do
				for k in pairs(side) do
					if not known[k] then
						known[k] = true
						table.insert(keys, k)
					end
				end
			end
			table.sort(keys, function(x, y)
				return tostring(x) < tostring(y)
			end)
			for i = 1, #keys do
				local k = keys[i]
				local name = if path == "" then tostring(k) else path .. "." .. tostring(k)
				if type(a[k]) == "table" and type(b[k]) == "table" then
					walk(a[k], b[k], name)
				elseif a[k] ~= b[k] then
					table.insert(changes, name .. " " .. describeValue(a[k], 30) .. " -> " .. describeValue(b[k], 30))
				end
			end
		end
		walk(old, new, "")
		if #changes == 0 then
			return "<- saved, nothing changed"
		end
		local shown = table.concat(changes, ", ", 1, math.min(3, #changes))
		return "<- " .. shown .. (if #changes > 3 then ", +" .. (#changes - 3) .. " more" else "")
	end

	local function findUnstorable(val, path, seen)
		local kind = type(val)
		if kind == "function" or kind == "thread" or kind == "userdata" or kind == "vector" then
			return path .. " is a " .. (if kind == "vector" then "Vector3" else kind)
		elseif kind == "string" and utf8.len(val) == nil then
			return path .. " is not valid UTF-8 text"
		elseif kind ~= "table" then
			return nil
		end
		local meta = getmetatable(val)
		if meta ~= nil then
			local name = if type(meta) == "table" then rawget(meta, "__rbxtype") else nil
			return path .. " is a " .. (name or "table with a metatable")
		end
		if seen[val] then
			return path .. " contains itself"
		end
		seen[val] = true
		for k, v in pairs(val) do
			local problem = findUnstorable(v, path .. "." .. tostring(k), seen)
			if problem then
				return problem
			end
		end
		seen[val] = nil
		return nil
	end

	-- What Roblox keeps of a value. A table with a list part keeps only the list, up to `#`;
	-- in other tables number keys become strings. Also returns the path of the first thing dropped.
	local function toStored(val, path)
		if type(val) == "buffer" then
			return copyBuffer(val), nil
		elseif type(val) ~= "table" then
			return val, nil
		end
		local out = {}
		local dropped = nil
		local length = #val
		for k, v in val do
			local name = path .. "." .. tostring(k)
			local isListItem = type(k) == "number" and k >= 1 and k <= length and k % 1 == 0
			if length > 0 and not isListItem then
				dropped = dropped or name
			else
				local copy, inner = toStored(v, name)
				out[if length > 0 or type(k) == "string" then k else tostring(k)] = copy
				dropped = dropped or inner
			end
		end
		return out, dropped
	end

	-- Returns the serialized size, the value as Roblox keeps it, and what got dropped from it.
	local function checkStorable(val, limit)
		local problem = findUnstorable(val, "value", {})
		if problem then
			error("104: Cannot store this value in a data store: " .. problem, 0)
		end
		local stored, dropped = toStored(val, "value")
		local isPlain = type(val) ~= "table" and type(val) ~= "buffer"
		local size = if isPlain then #tostring(val) + 2 else #host.jsonEncode(stored)
		if limit ~= nil and size > limit then
			error("ItemValueSizeTooLarge: Value size exceeds limit (32 KB)", 0)
		elseif size > MAX_VALUE_BYTES then
			error("105: Serialized value exceeds the 4 MB limit (" .. size .. " bytes)", 0)
		end
		return size, stored, dropped
	end

	-- A copy that looks different everywhere, to see whether a callback notices.
	local function disturb(val, shift)
		if type(val) == "number" then
			return val + shift
		elseif type(val) == "string" then
			return val .. "~"
		elseif type(val) ~= "table" then
			return val
		end
		local copy = {}
		for k, v in pairs(val) do
			copy[k] = disturb(v, shift)
		end
		return copy
	end

	local DROPPED = {
		GetAsync = "301: GetAsync request dropped. Request was throttled, but throttled request queue was full.",
		SetAsync = "302: SetAsync request dropped. Request was throttled, but throttled request queue was full.",
		IncrementAsync = "303: IncrementAsync request dropped. Request was throttled, but throttled request queue was full.",
		["UpdateAsync(read)"] = "304: UpdateAsync request dropped. Request was throttled, but throttled request queue was full.",
		UpdateAsync = "304: UpdateAsync request dropped. Request was throttled, but throttled request queue was full.",
		GetSortedAsync = "305: GetSorted request dropped. Request was throttled, but throttled request queue was full.",
		RemoveAsync = "306: RemoveAsync request dropped. Request was throttled, but throttled request queue was full.",
	}

	local function createPages(items, pageSize)
		local index = 1
		local pages = { IsFinished = #items <= pageSize }
		function pages:GetCurrentPage()
			local page = {}
			for i = index, math.min(index + pageSize - 1, #items) do
				table.insert(page, items[i])
			end
			return page
		end
		function pages:AdvanceToNextPageAsync()
			if pages.IsFinished then
				error("No pages to advance to", 2)
			end
			index += pageSize
			pages.IsFinished = index + pageSize > #items
		end
		return pages
	end

	local Cloud = {}

	-- cluster supplies: scheduler (never dies), decide(server, kind, label), log(server, text),
	-- lostUpdate(server, details), lostKey(server, details), crash(server, reason), limits (nil = unlimited),
	-- shouldProbe(server, label, callback) and cleared(probe, readsOld) for the UpdateAsync check.
	-- With `direct` every request is answered at once: direct(kind, store) runs before each
	-- request and may wait or raise an error. The other functions are not used then.
	function Cloud.new(cluster)
		local stores = {}
		local memory = { maps = {}, hashes = {}, queues = {} }
		local topics = {}
		local clock = cluster.scheduler
		local cloud = { requests = 0 }
		local direct = cluster.direct
		-- Nobody reads the log of a direct cloud, so do not spend time on its texts.
		local describeValue = if direct then tostring else describeValue
		local describeChange = if direct then tostring else describeChange

		local function unixNow()
			return EPOCH + clock.now()
		end

		local function openStore(name, scope, ordered)
			local id = (if ordered then "ordered" else "standard") .. "\0" .. (scope or "global") .. "\0" .. name
			local store = stores[id]
			if store == nil then
				store = { id = id, name = name, scope = scope or "global", ordered = ordered, entries = {} }
				stores[id] = store
			end
			return store
		end

		-- Throttled requests wait in the server, 30 per queue. They are lost if the server dies.
		local function waitForBudget(server, kind, title, cost)
			local limits = cluster.limits
			if limits == nil or cost == nil then
				return
			end
			local isGet = cost.access == "Read" or cost.access == "List"
			local queueName = cost.family .. (if isGet then "Get" else "Set")
			local queue = server.queues[queueName]
			if queue == nil then
				queue = {}
				server.queues[queueName] = queue
			end
			local reason = "earlier requests are waiting"
			if #queue == 0 then
				local blocked
				blocked, reason = limits.takeDataStore(server, cost)
				if blocked == nil then
					return
				end
			end
			if #queue >= Limits.QUEUE_SIZE then
				cluster.log(server, title .. " DROPPED: " .. Limits.QUEUE_SIZE .. " throttled requests already wait")
				error(DROPPED[kind] or (kind .. " request dropped. Request was throttled."), 0)
			end
			cluster.log(server, title .. " is throttled: " .. reason)
			table.insert(queue, { thread = coroutine.running(), cost = cost })
			if not queue.running then
				queue.running = true
				server.scheduler.spawn(function()
					while #queue > 0 do
						server.scheduler.wait(0.5)
						local index = 1
						while index <= #queue do
							local item = queue[index]
							local blocked = limits.takeDataStore(server, item.cost)
							if blocked == nil then
								table.remove(queue, index)
								server.scheduler.spawn(item.thread)
							elseif blocked == "key" then
								index += 1
							else
								break
							end
						end
					end
					queue.running = false
				end)
			end
			coroutine.yield()
		end

		local function memoryInUse()
			local total = 0
			for _, group in ipairs({ memory.maps, memory.hashes }) do
				for _, bucket in pairs(group) do
					for key, entry in pairs(bucket) do
						if entry.expiresAt > clock.now() then
							total += entry.bytes + #key
						end
					end
				end
			end
			for _, queue in pairs(memory.queues) do
				for _, item in ipairs(queue.items) do
					if item.expiresAt > clock.now() then
						total += item.bytes
					end
				end
			end
			return total
		end

		local function checkMemoryRoom(added)
			local limits = cluster.limits
			if limits and added > 0 and memoryInUse() + added > limits.memoryBytes() then
				error("TotalMemoryOverLimit: the game reached its memory store size quota", 0)
			end
		end

		-- Sends one request. `apply` runs in the cloud and returns the reply. Yields until the reply.
		local function request(server, kind, label, isWrite, apply, cost)
			if direct then
				-- UpdateAsync is one call: its read part stands for both.
				local method = string.gsub(kind, "%(read%)$", "")
				if method ~= kind or not string.find(kind, "UpdateAsync", 1, true) then
					cloud.requests += 1
					direct(method, if cost then cost.store else nil)
				end
				local result = table.pack(apply())
				return table.unpack(result, 2, result.n)
			end
			local thread = coroutine.running()
			if server.owner.dead then
				return coroutine.yield()
			end
			cloud.requests += 1
			local title = kind .. " " .. label
			waitForBudget(server, kind, title, cost)
			local fate = cluster.decide(server, kind, label, isWrite)
			-- Requests from one server for one key keep their order.
			local queueKey = label
			local arrival = math.max(clock.now() + fate.uplink, server.keyArrival[queueKey] or 0)
			server.keyArrival[queueKey] = arrival + 0.001

			local function reply(...)
				server.scheduler.delay(fate.downlink, thread, ...)
			end

			clock.delay(arrival - clock.now(), function()
				if fate.fault == "rejected" then
					cluster.log(server, title .. " FAILED, nothing was changed")
					reply(false, "502: API Services rejected request with error. HTTP 503 (Service Unavailable)")
					return
				end
				local result = table.pack(pcall(apply))
				if not result[1] then
					cluster.log(server, title .. " error: " .. tostring(result[2]))
					reply(false, result[2])
					return
				end
				local note = result[2]
				if note ~= nil then
					cluster.log(server, title .. " " .. note)
				end
				if fate.fault == "crashed" then
					cluster.crash(server, "right after " .. title)
					return
				end
				if fate.fault == "lostReply" then
					cluster.log(server, "   ...the write was applied, but the server got an error back")
					reply(false, "501: Request timed out. The final state of the write is unknown")
					return
				end
				reply(true, table.unpack(result, 3, result.n))
			end)

			local answer = table.pack(coroutine.yield())
			if not answer[1] then
				error(answer[2], 0)
			end
			return table.unpack(answer, 2, answer.n)
		end

		local function keyInfo(entry)
			local userIds = deepClone(entry.userIds or {})
			local metadata = deepClone(entry.metadata or {})
			return {
				Version = entry.versionId,
				CreatedTime = entry.created,
				UpdatedTime = entry.updated,
				GetUserIds = function()
					return userIds
				end,
				GetMetadata = function()
					return metadata
				end,
			}
		end

		local function commit(server, store, key, value, bytes, userIds, metadata)
			local old = store.entries[key]
			local number = if old then old.number + 1 else 1
			local entry = {
				value = deepClone(value),
				bytes = bytes,
				number = number,
				versionId = string.format("%016X.%04d", number, number),
				writer = server,
				created = if old and old.value ~= nil then old.created else math.floor(unixNow() * 1000),
				updated = math.floor(unixNow() * 1000),
				userIds = userIds,
				metadata = metadata,
				previous = old,
			}
			store.entries[key] = entry
			return entry
		end

		-- Reports a blind overwrite: this server read the key, another server then saved
		-- something different, and this write replaces it without ever having seen it.
		local function checkLostUpdate(server, store, key, newValue, kind)
			local seen = server.seen[store.id .. "\0" .. key]
			local current = store.entries[key]
			if direct or store.ordered or seen == nil or current == nil or current.writer == server then
				return
			end
			if seen.number >= current.number then
				return
			end
			if sameValue(current.value, seen.value) or sameValue(current.value, newValue) then
				return
			end
			cluster.lostUpdate(server, {
				kind = kind,
				store = store.name,
				key = key,
				seen = seen.value,
				lost = current.value,
				lostWriter = current.writer.name,
				written = newValue,
			})
		end

		-- UpdateAsync hands over the latest value, but a callback can ignore it. When another
		-- server's change disappears, call the callback again with different old values: if the
		-- answer never moves, it does not look at the old value.
		local function checkIgnoredOldValue(server, store, key, callback, info, seen, base, written)
			if direct or store.ordered or seen == nil or base == nil or base.writer == server then
				return
			end
			if seen.number >= base.number or sameValue(base.value, seen.value) or sameValue(base.value, written) then
				return
			end
			local probe = cluster.shouldProbe(server, store.name .. "/" .. key, callback)
			if probe == nil then
				return
			end

			-- Without an earlier value, nil would only show which defaults the callback fills in.
			local earlier = if seen.value == nil then disturb(base.value, 2097152) else seen.value
			local inputs = { earlier, disturb(base.value, 1048576), disturb(base.value, -1048576) }
			local answers = {}
			for i = 1, 3 do
				local runner = coroutine.create(callback)
				local ok, answer = coroutine.resume(runner, deepClone(inputs[i]), info)
				if not ok or coroutine.status(runner) ~= "dead" or answer == nil then
					cluster.cleared(probe, true)
					return
				end
				answers[i] = deepClone(answer)
			end

			-- Fields copied from the old value are fine. What counts is a number that another
			-- server changed and that this write put back to what this server knew before.
			local rolledBack, readsOld = false, false
			local function walk(new, latest, known, a, b, c, ia, ib, ic)
				if type(new) == "table" then
					local function field(t, k)
						return if type(t) == "table" then t[k] else nil
					end
					for k, v in pairs(new) do
						walk(
							v,
							field(latest, k),
							field(known, k),
							field(a, k),
							field(b, k),
							field(c, k),
							field(ia, k),
							field(ib, k),
							field(ic, k)
						)
					end
					return
				end
				local constant = new == a and new == b and new == c
				local copied = new == latest and a == ia and b == ib and c == ic
				if not constant and not copied then
					readsOld = true
				elseif constant and type(new) == "number" and new == known and latest ~= known then
					rolledBack = true
				end
			end
			walk(
				written,
				base.value,
				seen.value,
				answers[1],
				answers[2],
				answers[3],
				inputs[1],
				inputs[2],
				inputs[3]
			)
			local sameEveryTime = sameValue(written, answers[1])
				and sameValue(written, answers[2])
				and sameValue(written, answers[3])
			if not sameEveryTime and (readsOld or not rolledBack) then
				cluster.cleared(probe, readsOld)
				return
			end
			cluster.lostUpdate(server, {
				kind = "UpdateAsync, whose callback ignores the old value",
				store = store.name,
				key = key,
				seen = seen.value,
				lost = base.value,
				lostWriter = base.writer.name,
				written = written,
			})
		end

		local function createStoreHandle(server, name, scope, ordered)
			local store = openStore(name, scope, ordered)
			local cache = {}
			local handle = {}
			local family = if ordered then "Ordered" else "Standard"

			local function cost(access, key, bytes)
				if key and access == "Read" then
					local entry = store.entries[key]
					bytes = if entry then entry.bytes else 0
				end
				return {
					store = store,
					family = family,
					access = access,
					key = if key then store.id .. "\0" .. key else nil,
					bytes = bytes,
				}
			end
			local function markSeen(key, entry)
				server.seen[store.id .. "\0" .. key] =
					{ number = if entry then entry.number else 0, value = if entry then entry.value else nil }
			end
			local function remember(key, entry)
				if direct then
					return
				end
				cache[key] = { entry = entry, untilTime = clock.now() + GET_CACHE_SECONDS }
			end
			local function normalizeKey(key)
				local k = tostring(key)
				if key == nil or k == "" then
					error("101: Key name can't be empty.", 3)
				elseif #k > 50 then
					error("102: Key name exceeds the 50 character limit.", 3)
				end
				return k
			end
			local function reportDropped(kind, key, dropped)
				if dropped and not direct then
					cluster.lostKey(server, { kind = kind, store = store.name, key = key, path = dropped })
				end
			end
			local function present(entry)
				if entry == nil or entry.value == nil then
					return nil, nil
				end
				return deepClone(entry.value), if ordered then nil else keyInfo(entry)
			end

			function handle:GetAsync(key, options)
				local k = normalizeKey(key)
				local hit = cache[k]
				local useCache = options == nil or options.UseCache ~= false
				if useCache and hit and hit.untilTime > clock.now() then
					markSeen(k, hit.entry)
					cluster.log(
						server,
						"GetAsync " .. name .. "/" .. k .. " -> " .. describeValue(hit.entry and hit.entry.value) .. " (4 s cache)"
					)
					return present(hit.entry)
				end
				local entry = request(server, "GetAsync", name .. "/" .. k, false, function()
					local found = store.entries[k]
					return "-> " .. describeValue(found and found.value), found
				end, cost("Read", k))
				markSeen(k, entry)
				remember(k, entry)
				return present(entry)
			end

			local function write(kind, key, value, bytes, userIds, options, compute)
				local k = normalizeKey(key)
				local metadata = if options and options.GetMetadata then options:GetMetadata() else nil
				local entry, previous = request(server, kind, name .. "/" .. k, true, function()
					local old = store.entries[k]
					local nextValue = if compute then compute(old and old.value) else value
					if compute == nil then
						checkLostUpdate(server, store, k, nextValue, kind)
					end
					local new = commit(server, store, k, nextValue, bytes, userIds, metadata)
					markSeen(k, new)
					return describeChange(old and old.value, nextValue), new, old
				end, cost(if kind == "RemoveAsync" then "Remove" else "Write", k, bytes))
				remember(k, entry)
				return entry, previous
			end

			function handle:SetAsync(key, value, userIds, options)
				if value == nil then
					error("103: Cannot store nil in a data store. Use RemoveAsync.", 2)
				end
				if ordered and (type(value) ~= "number" or value ~= math.floor(value)) then
					error("103: OrderedDataStore only stores whole numbers.", 2)
				end
				local bytes, stored, dropped = checkStorable(value)
				reportDropped("SetAsync", key, dropped)
				local entry = write("SetAsync", key, stored, bytes, deepClone(userIds), options)
				return entry.versionId
			end

			function handle:IncrementAsync(key, delta, userIds, options)
				local amount = if delta == nil then 1 else delta
				local entry = write("IncrementAsync", key, nil, 16, deepClone(userIds), options, function(old)
					if old ~= nil and type(old) ~= "number" then
						error("103: IncrementAsync needs a number in this key.", 0)
					end
					return (old or 0) + amount
				end)
				return entry.value
			end

			function handle:RemoveAsync(key)
				local _, previous = write("RemoveAsync", key, nil, 0, nil, nil)
				return present(previous)
			end

			function handle:UpdateAsync(key, transform)
				local k = normalizeKey(key)
				local label = name .. "/" .. k
				local seenBefore = server.seen[store.id .. "\0" .. k]
				while true do
					local base = request(server, "UpdateAsync(read)", label, false, function()
						return nil, store.entries[k]
					end, cost("Read", k))
					markSeen(k, base)
					local current, info = present(base)

					local outcome
					local runner = coroutine.create(function()
						return transform(current, info)
					end)
					outcome = table.pack(coroutine.resume(runner))
					if not outcome[1] then
						error(outcome[2], 0)
					elseif coroutine.status(runner) ~= "dead" then
						error("UpdateAsync: the callback must not yield (no task.wait or Async calls inside it)", 0)
					end
					local value, userIds, metadata = outcome[2], outcome[3], outcome[4]
					if value == nil then
						cluster.log(server, "UpdateAsync " .. label .. " cancelled by its callback")
						return nil
					end
					local bytes, stored, dropped = checkStorable(value)
					reportDropped("UpdateAsync", k, dropped)
					value, userIds, metadata = stored, deepClone(userIds), deepClone(metadata)

					local entry = request(server, "UpdateAsync", label, true, function()
						local latest = store.entries[k]
						if latest ~= base then
							return "retries: " .. latest.writer.name .. " saved in between", nil
						end
						checkIgnoredOldValue(server, store, k, transform, info, seenBefore, base, value)
						local new = commit(server, store, k, value, bytes, userIds, metadata)
						markSeen(k, new)
						return describeChange(base and base.value, value), new
					end, cost("Write", k, bytes))
					if entry ~= nil then
						remember(k, entry)
						return present(entry)
					end
				end
			end

			if ordered then
				function handle:GetSortedAsync(ascending, pageSize, minValue, maxValue)
					local items = request(server, "GetSortedAsync", name, false, function()
						local list = {}
						for k, entry in pairs(store.entries) do
							local v = entry.value
							if v ~= nil and (minValue == nil or v >= minValue) and (maxValue == nil or v <= maxValue) then
								table.insert(list, { key = k, value = v })
							end
						end
						table.sort(list, function(a, b)
							if a.value == b.value then
								return a.key < b.key
							elseif ascending then
								return a.value < b.value
							end
							return a.value > b.value
						end)
						return "-> " .. #list .. " entries", list
					end, cost("List"))
					return createPages(items, pageSize or 50)
				end
			else
				function handle:ListKeysAsync(prefix, pageSize, _cursor, excludeDeleted)
					local items = request(server, "ListKeysAsync", name, false, function()
						local list = {}
						for k, entry in pairs(store.entries) do
							local matches = prefix == nil or string.sub(k, 1, #prefix) == prefix
							if matches and (entry.value ~= nil or not excludeDeleted) then
								table.insert(list, { KeyName = k })
							end
						end
						table.sort(list, function(a, b)
							return a.KeyName < b.KeyName
						end)
						return "-> " .. #list .. " keys", list
					end, cost("List"))
					return createPages(items, if pageSize and pageSize > 0 then pageSize else 50)
				end

				function handle:GetVersionAsync(key, version)
					local k = normalizeKey(key)
					local entry = request(server, "GetVersionAsync", name .. "/" .. k, false, function()
						local cursor = store.entries[k]
						while cursor ~= nil and cursor.versionId ~= version do
							cursor = cursor.previous
						end
						if cursor == nil then
							error("511: The version id is not valid.", 0)
						end
						return "-> " .. describeValue(cursor.value), cursor
					end, cost("Read", k))
					return present(entry)
				end

				function handle:ListVersionsAsync(key, sortDirection, minDate, maxDate, pageSize)
					local k = normalizeKey(key)
					local items = request(server, "ListVersionsAsync", name .. "/" .. k, false, function()
						local list = {}
						local cursor = store.entries[k]
						while cursor ~= nil do
							local at = cursor.updated
							if (minDate == nil or at >= minDate) and (maxDate == nil or at <= maxDate) then
								table.insert(list, {
									Version = cursor.versionId,
									CreatedTime = at,
									IsDeleted = cursor.value == nil,
								})
							end
							cursor = cursor.previous
						end
						if sortDirection == nil or tostring(sortDirection) ~= "Enum.SortDirection.Descending" then
							local reversed = {}
							for i = #list, 1, -1 do
								table.insert(reversed, list[i])
							end
							list = reversed
						end
						return "-> " .. #list .. " versions", list
					end, cost("List"))
					return createPages(items, if pageSize and pageSize > 0 then pageSize else 1024)
				end
			end

			return handle
		end

		local function liveEntry(bucket, key)
			local entry = bucket[key]
			if entry ~= nil and entry.expiresAt <= clock.now() then
				bucket[key] = nil
				return nil
			end
			return entry
		end

		local function checkExpiration(expiration)
			if type(expiration) ~= "number" or expiration < 0 or expiration > 3888000 then
				error("MemoryStore: expiration must be a number of seconds from 0 to 3,888,000 (45 days)", 3)
			end
		end

		local function useExtraUnits(amount)
			if cluster.limits and amount > 0 then
				cluster.limits.useMemoryUnits(amount)
			end
		end

		local function memoryRequest(server, kind, label, isWrite, apply, units)
			return request(server, kind, label, isWrite, function()
				local limits = cluster.limits
				if limits and units ~= 0 then
					if not limits.hasMemoryUnits() then
						error("TotalRequestsOverLimit: the game used up its memory store request units", 0)
					end
					limits.useMemoryUnits(units or 1)
				end
				return apply()
			end)
		end

		local function createMapHandle(server, kindName, name, bucket, isSorted)
			local handle = {}
			local label = name .. "/"

			local function normalizeKey(key)
				if type(key) ~= "string" and type(key) ~= "number" then
					error("MemoryStore: the key must be a string, got " .. typeof(key), 3)
				end
				local k = tostring(key)
				if k == "" or #k > 128 then
					error("MemoryStore: the key must have 1 to 128 characters", 3)
				end
				return k
			end

			function handle:GetAsync(key)
				key = normalizeKey(key)
				local value, sortKey = memoryRequest(server, kindName .. ".GetAsync", label .. key, false, function()
					local entry = liveEntry(bucket, key)
					if entry == nil then
						return "-> nil", nil, nil
					end
					return "-> " .. describeValue(entry.value), deepClone(entry.value), entry.sortKey
				end)
				return value, sortKey
			end

			function handle:SetAsync(key, value, expiration, sortKey)
				key = normalizeKey(key)
				checkExpiration(expiration)
				local bytes, copy = checkStorable(value, Limits.MEMORY_VALUE_BYTES)
				memoryRequest(server, kindName .. ".SetAsync", label .. key, true, function()
					local old = liveEntry(bucket, key)
					checkMemoryRoom(bytes - (if old then old.bytes else -#key))
					bucket[key] = { bytes = bytes, value = copy, sortKey = sortKey, expiresAt = clock.now() + expiration, stamp = {} }
					return "<- " .. describeValue(copy)
				end)
				return true
			end

			function handle:RemoveAsync(key)
				key = normalizeKey(key)
				memoryRequest(server, kindName .. ".RemoveAsync", label .. key, true, function()
					bucket[key] = nil
					return "removed"
				end)
			end

			function handle:UpdateAsync(key, transform, expiration)
				key = normalizeKey(key)
				checkExpiration(expiration)
				while true do
					local base = memoryRequest(server, kindName .. ".UpdateAsync(read)", label .. key, false, function()
						return nil, liveEntry(bucket, key)
					end)
					local value, sortKey = transform(if base then deepClone(base.value) else nil, base and base.sortKey)
					if value == nil then
						return nil
					end
					local bytes, copy = checkStorable(value, Limits.MEMORY_VALUE_BYTES)
					local done = memoryRequest(server, kindName .. ".UpdateAsync", label .. key, true, function()
						if liveEntry(bucket, key) ~= base then
							return "retries: another server changed it in between", false
						end
						checkMemoryRoom(bytes - (if base then base.bytes else -#key))
						bucket[key] =
							{ bytes = bytes, value = copy, sortKey = sortKey, expiresAt = clock.now() + expiration, stamp = {} }
						return "<- " .. describeValue(copy), true
					end, if isSorted then 0 else 1)
					if done then
						return deepClone(copy), sortKey
					end
				end
			end

			local function listLive()
				local list = {}
				local keys = {}
				for k in pairs(bucket) do
					table.insert(keys, k)
				end
				table.sort(keys)
				for i = 1, #keys do
					local entry = liveEntry(bucket, keys[i])
					if entry ~= nil then
						table.insert(list, { key = keys[i], value = deepClone(entry.value), sortKey = entry.sortKey })
					end
				end
				return list
			end

			if isSorted then
				local function rank(sortKey)
					return if sortKey == nil then 3 elseif type(sortKey) == "number" then 1 else 2
				end
				local function before(a, b)
					if a.sortKey == b.sortKey then
						return a.key < b.key
					end
					local ra, rb = rank(a.sortKey), rank(b.sortKey)
					if ra ~= rb then
						return ra < rb
					end
					return a.sortKey < b.sortKey
				end
				function handle:GetRangeAsync(direction, count, lower, upper)
					local descending = tostring(direction) == "Enum.SortDirection.Descending"
					return memoryRequest(server, kindName .. ".GetRangeAsync", name, false, function()
						local list = listLive()
						table.sort(list, before)
						local out = {}
						local from, to, step = 1, #list, 1
						if descending then
							from, to, step = #list, 1, -1
						end
						for i = from, to, step do
							local item = list[i]
							local function bound(b)
								return { key = b.key or item.key, sortKey = if b.sortKey == nil then item.sortKey else b.sortKey }
							end
							local aboveLower = lower == nil or before(bound(lower), item)
							local belowUpper = upper == nil or before(item, bound(upper))
							if aboveLower and belowUpper then
								table.insert(out, item)
								if #out >= (count or 100) then
									break
								end
							end
						end
						useExtraUnits(#out - 1)
						return "-> " .. #out .. " entries", out
					end)
				end
				function handle:GetSizeAsync()
					return memoryRequest(server, kindName .. ".GetSizeAsync", name, false, function()
						local size = #listLive()
						return "-> " .. size, size
					end)
				end
			else
				function handle:ListItemsAsync(count)
					local items = memoryRequest(server, kindName .. ".ListItemsAsync", name, false, function()
						local list = listLive()
						useExtraUnits(#list)
						return "-> " .. #list .. " items", list
					end)
					return createPages(items, count or 100)
				end
			end
			return handle
		end

		local function createQueueHandle(server, name, invisibility)
			memory.queues[name] = memory.queues[name] or { items = {}, order = 0, reads = 0 }
			local queue = memory.queues[name]
			local hideFor = invisibility or 30
			local handle = {}

			function handle:AddAsync(value, expiration, priority)
				checkExpiration(expiration)
				local bytes, copy = checkStorable(value, Limits.MEMORY_VALUE_BYTES)
				memoryRequest(server, "Queue.AddAsync", name, true, function()
					checkMemoryRoom(bytes)
					queue.order += 1
					table.insert(queue.items, {
						value = copy,
						bytes = bytes,
						priority = priority or 0,
						order = queue.order,
						expiresAt = clock.now() + expiration,
						hiddenUntil = 0,
					})
					table.sort(queue.items, function(a, b)
						if a.priority ~= b.priority then
							return a.priority > b.priority
						end
						return a.order < b.order
					end)
					return "<- " .. describeValue(copy)
				end)
			end

			function handle:ReadAsync(count, allOrNothing, waitTimeout)
				local wanted = count or 1
				local deadline = if waitTimeout == nil or waitTimeout < 0 then math.huge else clock.now() + waitTimeout
				while true do
					local values, id = memoryRequest(server, "Queue.ReadAsync", name, false, function()
						local now = clock.now()
						local picked = {}
						for i = #queue.items, 1, -1 do
							if queue.items[i].expiresAt <= now then
								table.remove(queue.items, i)
							end
						end
						for i = 1, #queue.items do
							if #picked < wanted and queue.items[i].hiddenUntil <= now then
								table.insert(picked, queue.items[i])
							end
						end
						if #picked == 0 or (allOrNothing and #picked < wanted) then
							return nil, nil, nil
						end
						queue.reads += 1
						local readId = "read-" .. queue.reads
						local out = {}
						for i = 1, #picked do
							picked[i].hiddenUntil = now + hideFor
							picked[i].readId = readId
							table.insert(out, deepClone(picked[i].value))
						end
						useExtraUnits(#out - 1)
						return "-> " .. describeValue(out), out, readId
					end)
					if values ~= nil then
						return values, id
					elseif clock.now() >= deadline then
						return {}, nil
					end
					server.scheduler.wait(math.max(0.01, math.min(2, deadline - clock.now())))
				end
			end

			function handle:GetSizeAsync(excludeInvisible)
				return memoryRequest(server, "Queue.GetSizeAsync", name, false, function()
					local now = clock.now()
					local size = 0
					for _, item in ipairs(queue.items) do
						if item.expiresAt > now and (not excludeInvisible or item.hiddenUntil <= now) then
							size += 1
						end
					end
					return "-> " .. size, size
				end)
			end

			function handle:RemoveAsync(readId)
				memoryRequest(server, "Queue.RemoveAsync", name, true, function()
					local now = clock.now()
					for i = #queue.items, 1, -1 do
						local item = queue.items[i]
						if item.readId == readId and item.hiddenUntil > now then
							table.remove(queue.items, i)
						end
					end
					return "removed " .. tostring(readId)
				end)
			end

			return handle
		end

		-- Points one server's cloud services at this shared cloud.
		function cloud.connect(server, env)
			local handles = {}
			local function cached(id, build)
				if handles[id] == nil then
					handles[id] = build()
				end
				return handles[id]
			end

			local dataStore = rawget(env.DataStore, "_state").extras
			dataStore.GetDataStore = function(_, name, scope)
				return cached("standard\0" .. (scope or "global") .. "\0" .. name, function()
					return createStoreHandle(server, name, scope, false)
				end)
			end
			dataStore.GetOrderedDataStore = function(_, name, scope)
				return cached("ordered\0" .. (scope or "global") .. "\0" .. name, function()
					return createStoreHandle(server, name, scope, true)
				end)
			end
			dataStore.GetGlobalDataStore = function()
				return dataStore.GetDataStore(nil, "__Global__")
			end

			dataStore.ListDataStoresAsync = function(_, prefix, pageSize)
				local items = request(server, "ListDataStoresAsync", "all stores", false, function()
					local seen, list = {}, {}
					for _, store in stores do
						if not store.ordered and not seen[store.name] and next(store.entries) ~= nil then
							seen[store.name] = true
							if prefix == nil or string.sub(store.name, 1, #prefix) == prefix then
								table.insert(list, { DataStoreName = store.name })
							end
						end
					end
					table.sort(list, function(a, b)
						return a.DataStoreName < b.DataStoreName
					end)
					return "-> " .. #list .. " stores", list
				end)
				return createPages(items, if pageSize and pageSize > 0 then pageSize else 50)
			end
			dataStore.GetRequestBudgetForRequestType = function(_, requestType)
				return if cluster.limits then cluster.limits.budgetFor(server, requestType) else 10000
			end
			dataStore.SetRateLimitForRequestType = function(_, requestType, base, perPlayer)
				if cluster.limits then
					cluster.limits.configure(server, requestType, base, perPlayer)
				end
			end

			local memoryStore = rawget(env.MemoryStore, "_state").extras
			memoryStore.GetSortedMap = function(_, name)
				memory.maps[name] = memory.maps[name] or {}
				return cached("map\0" .. name, function()
					return createMapHandle(server, "SortedMap", name, memory.maps[name], true)
				end)
			end
			memoryStore.GetHashMap = function(_, name)
				memory.hashes[name] = memory.hashes[name] or {}
				return cached("hash\0" .. name, function()
					return createMapHandle(server, "HashMap", name, memory.hashes[name], false)
				end)
			end
			memoryStore.GetQueue = function(_, name, invisibility)
				return cached("queue\0" .. name, function()
					return createQueueHandle(server, name, invisibility)
				end)
			end

			if env.MessagingService == nil then
				return
			end
			local messaging = rawget(env.MessagingService, "_state").extras
			local function checkTopic(topic)
				if type(topic) ~= "string" or #topic < 1 or #topic > 80 then
					error("MessagingService: a topic must be a string of 1 to 80 characters", 3)
				end
			end
			messaging.SubscribeAsync = function(_, topic, callback)
				checkTopic(topic)
				return request(server, "SubscribeAsync", topic, false, function()
					local open = 0
					for _, listeners in pairs(topics) do
						for _, listener in ipairs(listeners) do
							if listener.server == server and listener.connection.Connected then
								open += 1
							end
						end
					end
					if cluster.limits and not cluster.limits.takeSubscribe(server, open) then
						error("MessagingService: this server reached its subscription limit", 0)
					end
					local connection = { Connected = true }
					function connection:Disconnect()
						connection.Connected = false
					end
					topics[topic] = topics[topic] or {}
					table.insert(topics[topic], { server = server, connection = connection, callback = callback })
					return nil, connection
				end)
			end
			messaging.PublishAsync = function(_, topic, data)
				checkTopic(topic)
				local bytes, payload = checkStorable(data)
				if type(payload) == "table" and bytes > MAX_MESSAGE_BYTES then
					error("MessagingService: message is larger than 1 kB", 2)
				end
				request(server, "PublishAsync", topic, false, function()
					if cluster.limits and not cluster.limits.takePublish(server) then
						error("MessagingService: this server sent too many messages this minute", 0)
					end
					local sent = unixNow()
					local listeners = topics[topic] or {}
					for i = 1, #listeners do
						local listener = listeners[i]
						if listener.server.owner.dead or not listener.connection.Connected then
							continue
						end
						local delivery = cluster.decide(listener.server, "Message", topic, false)
						if delivery.fault == "lostMessage" then
							cluster.log(listener.server, "message on " .. topic .. " never arrived")
							continue
						end
						if cluster.limits and not cluster.limits.takeDelivery(topic) then
							cluster.log(listener.server, "message on " .. topic .. " dropped: too many messages this minute")
							continue
						end
						clock.delay(delivery.uplink, function()
							if listener.connection.Connected then
								cluster.log(listener.server, "receives message on " .. topic)
								listener.server.scheduler.spawn(
									listener.callback,
									{ Data = deepClone(payload), Sent = sent }
								)
							end
						end)
					end
					return "<- " .. describeValue(payload)
				end)
			end
		end

		-- Empties the cloud. Handles that scripts already hold stay connected to it.
		function cloud.clearStores()
			for _, store in pairs(stores) do
				table.clear(store.entries)
			end
		end

		function cloud.clearMemory()
			for _, group in ipairs({ memory.maps, memory.hashes }) do
				for _, bucket in pairs(group) do
					table.clear(bucket)
				end
			end
			for _, queue in pairs(memory.queues) do
				table.clear(queue.items)
			end
		end

		-- Reads the stored value directly, without a request.
		function cloud.saved(name, key, scope)
			local entry = openStore(name, scope, false).entries[tostring(key)]
			return if entry then deepClone(entry.value) else nil
		end

		function cloud.seed(name, key, value, scope)
			local bytes, stored = checkStorable(value)
			commit({ name = "test setup" }, openStore(name, scope, false), tostring(key), stored, bytes)
		end

		return cloud
	end

	Cloud.describeValue = describeValue
	return Cloud
end
