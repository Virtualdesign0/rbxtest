return function(scheduler)
	local Signal = {}
	Signal.__index = Signal
	Signal.__rbxtype = "RBXScriptSignal"

	local Connection = {}
	Connection.__index = Connection
	Connection.__rbxtype = "RBXScriptConnection"

	function Connection:Disconnect()
		if not self.Connected then
			return
		end
		self.Connected = false
		local list = self._signal._connections
		for i = 1, #list do
			if list[i] == self then
				table.remove(list, i)
				break
			end
		end
	end

	function Signal.new()
		return setmetatable({
			_connections = {},
			_waiters = {},
		}, Signal)
	end

	function Signal:Connect(fn)
		assert(type(fn) == "function", "RBXScriptSignal:Connect expects a function")
		local conn = setmetatable({
			Connected = true,
			_fn = fn,
			_signal = self,
		}, Connection)
		table.insert(self._connections, conn)
		return conn
	end

	function Signal:Once(fn)
		assert(type(fn) == "function", "RBXScriptSignal:Once expects a function")
		local conn
		conn = self:Connect(function(...)
			if conn.Connected then
				conn:Disconnect()
			end
			fn(...)
		end)
		return conn
	end

	function Signal:Wait()
		local thread = coroutine.running()
		assert(thread ~= nil, "RBXScriptSignal:Wait must be called inside a coroutine")
		table.insert(self._waiters, thread)
		return coroutine.yield()
	end

	function Signal:HasListeners()
		return #self._connections > 0 or #self._waiters > 0
	end

	function Signal:Fire(...)
		local args = table.pack(...)
		local waiters = self._waiters
		if #waiters > 0 then
			self._waiters = {}
			for i = 1, #waiters do
				scheduler.resumeThread(waiters[i], table.unpack(args, 1, args.n))
			end
		end

		local snapshot = table.clone(self._connections)
		for i = 1, #snapshot do
			local conn = snapshot[i]
			if conn.Connected then
				scheduler.spawn(conn._fn, table.unpack(args, 1, args.n))
			end
		end
	end

	function Signal:Destroy()
		for i = #self._connections, 1, -1 do
			self._connections[i].Connected = false
			self._connections[i] = nil
		end
		table.clear(self._waiters)
	end

	return Signal
end
