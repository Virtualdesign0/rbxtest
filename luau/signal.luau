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

	Connection.disconnect = Connection.Disconnect

	function Connection.__tostring()
		return "Connection"
	end

	-- An instance has many signals and most of them are never used, so the lists come with the first listener.
	local EMPTY = table.freeze({})

	function Signal.new()
		return setmetatable({ _connections = EMPTY, _waiters = EMPTY }, Signal)
	end

	local function checkListener(fn)
		return scheduler.toFunction(fn) or error("Attempt to connect failed: Passed value is not a function", 0)
	end

	function Signal:Connect(fn)
		fn = checkListener(fn)
		local conn = setmetatable({
			Connected = true,
			_fn = fn,
			_signal = self,
		}, Connection)
		if self._connections == EMPTY then
			self._connections = { conn }
		else
			table.insert(self._connections, conn)
		end
		return conn
	end

	function Signal:Once(fn)
		fn = checkListener(fn)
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
		if self._waiters == EMPTY then
			self._waiters = { thread }
		else
			table.insert(self._waiters, thread)
		end
		return coroutine.yield()
	end

	function Signal:HasListeners()
		return #self._connections > 0 or #self._waiters > 0
	end

	function Signal:Fire(...)
		local waiters = self._waiters
		if waiters ~= EMPTY then
			self._waiters = EMPTY
			for i = 1, #waiters do
				scheduler.resumeThread(waiters[i], ...)
			end
		end

		if #self._connections == 0 then
			return
		end
		local snapshot = table.clone(self._connections)
		for i = 1, #snapshot do
			local conn = snapshot[i]
			if conn.Connected then
				scheduler.spawn(conn._fn, ...)
			end
		end
	end

	function Signal:Destroy()
		for i = #self._connections, 1, -1 do
			self._connections[i].Connected = false
		end
		self._connections = EMPTY
		self._waiters = EMPTY
	end

	Signal.ConnectParallel = Signal.Connect
	Signal.connect = Signal.Connect
	Signal.wait = Signal.Wait

	function Signal.__tostring()
		return "Signal"
	end

	return Signal
end
