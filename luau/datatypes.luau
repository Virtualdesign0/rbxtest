return function(host)
	local DataTypes = {}
	local vec = vector.create

	-- Roblox stores most numbers of its types with 32 bits, so 0.1 reads back as 0.10000000149011612.
	local function float(number)
		return vec(number, 0, 0).x
	end

	-- `typeof` for sandbox code: every Roblox type has its name in the metatable.
	local function typeOf(value)
		local meta = getmetatable(value)
		local name = if type(meta) == "table" then rawget(meta, "__rbxtype") else nil
		return if type(name) == "string" then name else type(value)
	end
	DataTypes.typeof = typeOf

	-- Makes the metatable of a type. `methods` holds functions, `getters` computed members, and
	-- `fields` the members that decide whether two values are equal.
	local function defineType(name, fields, methods, getters)
		local meta = { __rbxtype = name }
		methods = methods or {}
		getters = getters or {}
		function meta.__index(self, key)
			local getter = getters[key]
			if getter ~= nil then
				return getter(self)
			end
			local method = methods[key]
			if method == nil and host.strictInstances then
				error(tostring(key) .. " is not a valid member of " .. name, 2)
			end
			return method
		end
		function meta.__newindex(_, key)
			error(
				if getters[key] ~= nil or name == "Vector3"
					then tostring(key) .. " cannot be assigned to"
					else tostring(key) .. " is not a valid member of " .. name,
				2
			)
		end
		if fields then
			function meta.__eq(a, b)
				if getmetatable(a) ~= meta or getmetatable(b) ~= meta then
					return false
				end
				for _, field in fields do
					if a[field] ~= b[field] then
						return false
					end
				end
				return true
			end
		end
		return meta, methods, getters
	end

	local function samePoints(a, b)
		if #a ~= #b then
			return false
		end
		for i, point in a do
			if point ~= b[i] then
				return false
			end
		end
		return true
	end

	-- Vector3 is Luau's own vector type, as in Roblox: arithmetic, equality and table keys are built in.
	local Vector3 = {}
	local Vector3MT, Vector3Methods, Vector3Getters = defineType("Vector3")

	function Vector3.new(x, y, z)
		return vec(x or 0, y or 0, z or 0)
	end
	Vector3.zero = vec(0, 0, 0)
	Vector3.one = vec(1, 1, 1)
	Vector3.xAxis = vec(1, 0, 0)
	Vector3.yAxis = vec(0, 1, 0)
	Vector3.zAxis = vec(0, 0, 1)

	Vector3Getters.Magnitude = vector.magnitude
	Vector3Getters.Unit = function(self)
		return self / vector.magnitude(self)
	end
	Vector3Getters.magnitude = Vector3Getters.Magnitude
	Vector3Getters.unit = Vector3Getters.Unit
	Vector3Methods.Dot = vector.dot
	Vector3Methods.Cross = vector.cross
	Vector3Methods.Abs = vector.abs
	Vector3Methods.Ceil = vector.ceil
	Vector3Methods.Floor = vector.floor
	Vector3Methods.Sign = vector.sign
	Vector3Methods.Max = vector.max
	Vector3Methods.Min = vector.min
	Vector3Methods.Angle = vector.angle
	function Vector3Methods:Lerp(goal, alpha)
		return self + (goal - self) * alpha
	end
	Vector3Methods.lerp = Vector3Methods.Lerp
	function Vector3Methods:FuzzyEq(other, epsilon)
		local limit = epsilon or 1e-5
		local difference = vector.abs(self - other)
		return difference.x <= limit and difference.y <= limit and difference.z <= limit
	end
	function Vector3MT.__tostring(self)
		return string.format("%.9g, %.9g, %.9g", self.x, self.y, self.z)
	end
	host.setVectorMetatable(Vector3MT)

	local Vector2 = {}
	local Vector2MT, Vector2Methods, Vector2Getters = defineType("Vector2", { "X", "Y" })

	function Vector2.new(x, y)
		local rounded = vec(x or 0, y or 0, 0)
		return table.freeze(setmetatable({ X = rounded.x, Y = rounded.y }, Vector2MT))
	end
	Vector2.zero = Vector2.new(0, 0)
	Vector2.one = Vector2.new(1, 1)
	Vector2.xAxis = Vector2.new(1, 0)
	Vector2.yAxis = Vector2.new(0, 1)

	Vector2Getters.x = function(self)
		return self.X
	end
	Vector2Getters.y = function(self)
		return self.Y
	end
	Vector2Getters.Magnitude = function(self)
		return float(math.sqrt(self.X * self.X + self.Y * self.Y))
	end
	Vector2Getters.Unit = function(self)
		return self / math.sqrt(self.X * self.X + self.Y * self.Y)
	end
	Vector2Getters.magnitude = Vector2Getters.Magnitude
	Vector2Getters.unit = Vector2Getters.Unit
	function Vector2Methods:Dot(other)
		return self.X * other.X + self.Y * other.Y
	end
	function Vector2Methods:Cross(other)
		return self.X * other.Y - self.Y * other.X
	end
	function Vector2Methods:Lerp(goal, alpha)
		return self + (goal - self) * alpha
	end
	Vector2Methods.lerp = Vector2Methods.Lerp
	function Vector2Methods:FuzzyEq(other, epsilon)
		local limit = epsilon or 1e-5
		return math.abs(self.X - other.X) <= limit and math.abs(self.Y - other.Y) <= limit
	end
	-- Between 0 and pi, or between -pi and pi when the angle has a direction.
	function Vector2Methods:Angle(other, isSigned)
		local angle = math.atan2(self:Cross(other), self:Dot(other))
		return if isSigned then angle else math.abs(angle)
	end
	for name, fn in { Abs = math.abs, Ceil = math.ceil, Floor = math.floor, Sign = math.sign } do
		Vector2Methods[name] = function(self)
			return Vector2.new(fn(self.X), fn(self.Y))
		end
	end
	for name, fn in { Max = math.max, Min = math.min } do
		Vector2Methods[name] = function(self, ...)
			local x, y = self.X, self.Y
			for _, other in { ... } do
				x, y = fn(x, other.X), fn(y, other.Y)
			end
			return Vector2.new(x, y)
		end
	end

	-- Fills in the operators of a type with number parts: with another value of the type and,
	-- for * / and //, with a number.
	local OPERATORS = {
		__add = function(a, b)
			return a + b
		end,
		__sub = function(a, b)
			return a - b
		end,
		__mul = function(a, b)
			return a * b
		end,
		__div = function(a, b)
			return a / b
		end,
		__idiv = function(a, b)
			return a // b
		end,
	}
	local OPERATOR_NAMES = { __add = "add", __sub = "sub", __mul = "mul", __div = "div", __idiv = "idiv" }
	local function defineOperators(meta, fields, create, names)
		for _, name in names do
			local operator = OPERATORS[name]
			local takesNumbers = name ~= "__add" and name ~= "__sub"
			meta[name] = function(a, b)
				local aIsType, bIsType = getmetatable(a) == meta, getmetatable(b) == meta
				if
					not (aIsType and bIsType)
					and not (takesNumbers and (type(a) == "number" or type(b) == "number") and (aIsType or bIsType))
				then
					error(
						string.format(
							"attempt to perform arithmetic (%s) on %s and %s",
							OPERATOR_NAMES[name],
							typeOf(a),
							typeOf(b)
						),
						2
					)
				end
				local parts = {}
				for i, field in fields do
					parts[i] = operator(if aIsType then a[field] else a, if bIsType then b[field] else b)
				end
				return create(table.unpack(parts))
			end
		end
	end

	defineOperators(Vector2MT, { "X", "Y" }, Vector2.new, { "__add", "__sub", "__mul", "__div", "__idiv" })
	function Vector2MT.__unm(self)
		return Vector2.new(-self.X, -self.Y)
	end
	function Vector2MT.__tostring(self)
		return string.format("%.9g, %.9g", self.X, self.Y)
	end

	-- The old types with whole numbers from -32768 to 32767.
	local function int16(value)
		local whole = if value < 0 then math.ceil(value) else math.floor(value)
		return (whole + 32768) % 65536 - 32768
	end
	local function defineInt16Vector(name, fields)
		local meta = defineType(name, fields)
		local library = {}
		function library.new(...)
			local given = { ... }
			local out = {}
			for i, field in fields do
				out[field] = int16(given[i] or 0)
			end
			return table.freeze(setmetatable(out, meta))
		end
		defineOperators(meta, fields, library.new, { "__add", "__sub", "__mul", "__div" })
		function meta.__unm(self)
			return self * -1
		end
		function meta.__tostring(self)
			local parts = {}
			for i, field in fields do
				parts[i] = tostring(self[field])
			end
			return table.concat(parts, ", ")
		end
		return library
	end
	local Vector2int16 = defineInt16Vector("Vector2int16", { "X", "Y" })
	local Vector3int16 = defineInt16Vector("Vector3int16", { "X", "Y", "Z" })

	local Region3int16 = {}
	local Region3int16MT = defineType("Region3int16", { "Min", "Max" })
	function Region3int16.new(min, max)
		return table.freeze(setmetatable({ Min = min, Max = max }, Region3int16MT))
	end

	local Color3 = {}
	local Color3MT, Color3Methods, Color3Getters = defineType("Color3", { "R", "G", "B" })

	function Color3.new(r, g, b)
		local rounded = vec(r or 0, g or 0, b or 0)
		return table.freeze(setmetatable({ R = rounded.x, G = rounded.y, B = rounded.z }, Color3MT))
	end

	function Color3.fromRGB(r, g, b)
		return Color3.new((r or 0) / 255, (g or 0) / 255, (b or 0) / 255)
	end

	function Color3.fromHSV(h, s, v)
		local i = math.floor(h * 6)
		local f = h * 6 - i
		local p = v * (1 - s)
		local q = v * (1 - f * s)
		local t = v * (1 - (1 - f) * s)
		local m = i % 6
		if m == 0 then
			return Color3.new(v, t, p)
		elseif m == 1 then
			return Color3.new(q, v, p)
		elseif m == 2 then
			return Color3.new(p, v, t)
		elseif m == 3 then
			return Color3.new(p, q, v)
		elseif m == 4 then
			return Color3.new(t, p, v)
		end
		return Color3.new(v, p, q)
	end

	function Color3.fromHex(hex)
		local digits = string.gsub(hex, "^#", "")
		if #digits == 3 then
			digits = string.gsub(digits, ".", "%0%0")
		end
		if #digits ~= 6 or string.find(digits, "%X") then
			error("Unable to convert characters to hex value", 2)
		end
		local value = tonumber(digits, 16)
		return Color3.fromRGB(value // 65536, value // 256 % 256, value % 256)
	end

	Color3Getters.r = function(self)
		return self.R
	end
	Color3Getters.g = function(self)
		return self.G
	end
	Color3Getters.b = function(self)
		return self.B
	end

	function Color3Methods:Lerp(goal, alpha)
		return Color3.new(
			self.R + (goal.R - self.R) * alpha,
			self.G + (goal.G - self.G) * alpha,
			self.B + (goal.B - self.B) * alpha
		)
	end
	Color3Methods.lerp = Color3Methods.Lerp

	function Color3Methods:ToHSV()
		local r, g, b = self.R, self.G, self.B
		local highest = math.max(r, g, b)
		local range = highest - math.min(r, g, b)
		if range == 0 then
			return 0, 0, highest
		end
		local hue
		if highest == r then
			hue = (g - b) / range % 6
		elseif highest == g then
			hue = (b - r) / range + 2
		else
			hue = (r - g) / range + 4
		end
		return float(hue / 6), float(range / highest), highest
	end
	Color3.toHSV = Color3Methods.ToHSV

	function Color3Methods:ToHex()
		return string.format(
			"%02x%02x%02x",
			math.clamp(math.floor(self.R * 255 + 0.5), 0, 255),
			math.clamp(math.floor(self.G * 255 + 0.5), 0, 255),
			math.clamp(math.floor(self.B * 255 + 0.5), 0, 255)
		)
	end

	function Color3MT.__tostring(self)
		return string.format("%g, %g, %g", self.R, self.G, self.B)
	end

	local UDim = {}
	local UDimMT = defineType("UDim", { "Scale", "Offset" })
	function UDim.new(scale, offset)
		return table.freeze(setmetatable({ Scale = float(scale or 0), Offset = offset or 0 }, UDimMT))
	end
	defineOperators(UDimMT, { "Scale", "Offset" }, UDim.new, { "__add", "__sub" })
	function UDimMT.__unm(self)
		return UDim.new(-self.Scale, -self.Offset)
	end
	function UDimMT.__tostring(self)
		return string.format("%.9g, %.9g", self.Scale, self.Offset)
	end

	local UDim2 = {}
	local UDim2MT, UDim2Methods, UDim2Getters = defineType("UDim2", { "X", "Y" })
	function UDim2.new(xs, xo, ys, yo)
		local x, y
		if getmetatable(xs) == UDimMT then
			x, y = xs, xo or UDim.new(0, 0)
		else
			x, y = UDim.new(xs, xo), UDim.new(ys, yo)
		end
		return table.freeze(setmetatable({ X = x, Y = y }, UDim2MT))
	end
	function UDim2.fromScale(xs, ys)
		return UDim2.new(xs, 0, ys, 0)
	end
	function UDim2.fromOffset(xo, yo)
		return UDim2.new(0, xo, 0, yo)
	end
	UDim2Getters.Width = function(self)
		return self.X
	end
	UDim2Getters.Height = function(self)
		return self.Y
	end
	function UDim2Methods:Lerp(goal, alpha)
		return UDim2.new(
			self.X.Scale + (goal.X.Scale - self.X.Scale) * alpha,
			self.X.Offset + (goal.X.Offset - self.X.Offset) * alpha,
			self.Y.Scale + (goal.Y.Scale - self.Y.Scale) * alpha,
			self.Y.Offset + (goal.Y.Offset - self.Y.Offset) * alpha
		)
	end
	defineOperators(UDim2MT, { "X", "Y" }, UDim2.new, { "__add", "__sub" })
	function UDim2MT.__unm(self)
		return UDim2.new(-self.X, -self.Y)
	end
	function UDim2MT.__tostring(self)
		return "{" .. tostring(self.X) .. "}, {" .. tostring(self.Y) .. "}"
	end

	-- `_at` is the position; `_1`, `_2` and `_3` are the rows of the rotation matrix.
	local CFrame = {}
	local CFrameMT, CFrameMethods, CFrameGetters = defineType("CFrame", { "_at", "_1", "_2", "_3" })

	local function fromRows(at, row1, row2, row3)
		return table.freeze(setmetatable({ _at = at, _1 = row1, _2 = row2, _3 = row3 }, CFrameMT))
	end
	local function fromColumns(at, right, up, back)
		return fromRows(
			at,
			vec(right.x, up.x, back.x),
			vec(right.y, up.y, back.y),
			vec(right.z, up.z, back.z)
		)
	end
	local ZERO, X_AXIS, Y_AXIS, Z_AXIS = Vector3.zero, Vector3.xAxis, Vector3.yAxis, Vector3.zAxis
	local function fromPosition(at)
		return fromRows(at, X_AXIS, Y_AXIS, Z_AXIS)
	end

	local function fromQuaternion(at, x, y, z, w)
		local length = math.sqrt(x * x + y * y + z * z + w * w)
		if length == 0 then
			return fromPosition(at)
		end
		x, y, z, w = x / length, y / length, z / length, w / length
		return fromRows(
			at,
			vec(1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)),
			vec(2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)),
			vec(2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y))
		)
	end

	function CFrame.new(a, b, c, ...)
		if a == nil then
			return fromPosition(ZERO)
		elseif type(a) == "vector" then
			return if b ~= nil then CFrame.lookAt(a, b) else fromPosition(a)
		end
		local at = vec(a or 0, b or 0, c or 0)
		local count = select("#", ...)
		if count == 0 then
			return fromPosition(at)
		elseif count == 4 then
			return fromQuaternion(at, ...)
		elseif count == 9 then
			local r00, r01, r02, r10, r11, r12, r20, r21, r22 = ...
			return fromRows(at, vec(r00, r01, r02), vec(r10, r11, r12), vec(r20, r21, r22))
		end
		error("Invalid number of arguments: " .. count + 3, 2)
	end

	function CFrame.Angles(rx, ry, rz)
		local cx, sx = math.cos(rx or 0), math.sin(rx or 0)
		local cy, sy = math.cos(ry or 0), math.sin(ry or 0)
		local cz, sz = math.cos(rz or 0), math.sin(rz or 0)
		return fromRows(
			ZERO,
			vec(cy * cz, -cy * sz, sy),
			vec(sx * sy * cz + cx * sz, -sx * sy * sz + cx * cz, -sx * cy),
			vec(-cx * sy * cz + sx * sz, cx * sy * sz + sx * cz, cx * cy)
		)
	end
	CFrame.fromEulerAnglesXYZ = CFrame.Angles

	function CFrame.fromEulerAnglesYXZ(rx, ry, rz)
		local cx, sx = math.cos(rx or 0), math.sin(rx or 0)
		local cy, sy = math.cos(ry or 0), math.sin(ry or 0)
		local cz, sz = math.cos(rz or 0), math.sin(rz or 0)
		return fromRows(
			ZERO,
			vec(cy * cz + sy * sx * sz, -cy * sz + sy * sx * cz, sy * cx),
			vec(cx * sz, cx * cz, -sx),
			vec(-sy * cz + cy * sx * sz, sy * sz + cy * sx * cz, cy * cx)
		)
	end
	CFrame.fromOrientation = CFrame.fromEulerAnglesYXZ

	local function axesOfOrder(order)
		local name = if order == nil then "XYZ" elseif type(order) == "table" then order.Name else tostring(order)
		return string.byte(name, 1) - 87, string.byte(name, 2) - 87, string.byte(name, 3) - 87
	end

	-- `order` is an Enum.RotationOrder; the angles always come as x, y, z.
	function CFrame.fromEulerAngles(rx, ry, rz, order)
		local angles = { rx or 0, ry or 0, rz or 0 }
		local result = CFrame.identity
		for _, axis in { axesOfOrder(order) } do
			local turn = { 0, 0, 0 }
			turn[axis] = angles[axis]
			result *= CFrame.Angles(turn[1], turn[2], turn[3])
		end
		return result
	end

	function CFrame.fromAxisAngle(axis, angle)
		local length = vector.magnitude(axis)
		if length < 1e-12 or angle == 0 then
			return fromPosition(ZERO)
		end
		local x, y, z = axis.x / length, axis.y / length, axis.z / length
		local c, s = math.cos(angle), math.sin(angle)
		local t = 1 - c
		return fromRows(
			ZERO,
			vec(t * x * x + c, t * x * y - z * s, t * x * z + y * s),
			vec(t * x * y + z * s, t * y * y + c, t * y * z - x * s),
			vec(t * x * z - y * s, t * y * z + x * s, t * z * z + c)
		)
	end

	function CFrame.fromMatrix(pos, vX, vY, vZ)
		return fromColumns(pos, vX, vY, vZ or vX:Cross(vY).Unit)
	end

	function CFrame.lookAlong(at, direction, up)
		if vector.magnitude(direction) < 1e-6 then
			return fromPosition(at)
		end
		local forward = direction.Unit
		local right = forward:Cross(up or Y_AXIS)
		if right.Magnitude < 1e-6 then
			-- Looking straight along `up`: any right vector does.
			right = forward:Cross(-Z_AXIS)
			if right.Magnitude < 1e-6 then
				right = X_AXIS
			end
		end
		right = right.Unit
		return fromColumns(at, right, right:Cross(forward), -forward)
	end

	function CFrame.lookAt(at, target, up)
		return CFrame.lookAlong(at, target - at, up)
	end

	function CFrame.fromRotationBetweenVectors(from, to)
		local a, b = from.Unit, to.Unit
		local axis = a:Cross(b)
		if axis.Magnitude < 1e-6 then
			if a:Dot(b) > 0 then
				return fromPosition(ZERO)
			end
			axis = a:Cross(if math.abs(a.x) < 0.9 then X_AXIS else Y_AXIS)
		end
		return CFrame.fromAxisAngle(axis, a:Angle(b))
	end

	function CFrameMethods:GetComponents()
		local at, r1, r2, r3 = self._at, self._1, self._2, self._3
		return at.x, at.y, at.z, r1.x, r1.y, r1.z, r2.x, r2.y, r2.z, r3.x, r3.y, r3.z
	end
	CFrameMethods.components = CFrameMethods.GetComponents

	local function rotate(self, v)
		return vec(vector.dot(self._1, v), vector.dot(self._2, v), vector.dot(self._3, v))
	end
	local function rotateBack(self, v)
		return self._1 * v.x + self._2 * v.y + self._3 * v.z
	end

	function CFrameMethods:Inverse()
		return fromColumns(-rotateBack(self, self._at), self._1, self._2, self._3)
	end

	function CFrameMethods:ToAxisAngle()
		local _, _, _, r00, r01, r02, r10, r11, r12, r20, r21, r22 = self:GetComponents()
		local axis = vec(r21 - r12, r02 - r20, r10 - r01)
		local angle = math.atan2(vector.magnitude(axis), r00 + r11 + r22 - 1)
		if angle < 1e-6 then
			return X_AXIS, 0
		elseif math.pi - angle > 1e-3 then
			return axis.Unit, angle
		end
		-- Half a turn: the difference above is almost zero, so the axis comes from the diagonal.
		local xx, yy, zz = (r00 + 1) / 2, (r11 + 1) / 2, (r22 + 1) / 2
		local found
		if xx >= yy and xx >= zz then
			found = vec(xx, (r01 + r10) / 4, (r02 + r20) / 4)
		elseif yy >= zz then
			found = vec((r01 + r10) / 4, yy, (r12 + r21) / 4)
		else
			found = vec((r02 + r20) / 4, (r12 + r21) / 4, zz)
		end
		return if found:Dot(axis) < 0 then -found.Unit else found.Unit, angle
	end

	function CFrameMethods:ToEulerAngles(order)
		local i, j, k = axesOfOrder(order)
		local _, _, _, r00, r01, r02, r10, r11, r12, r20, r21, r22 = self:GetComponents()
		local r = { { r00, r01, r02 }, { r10, r11, r12 }, { r20, r21, r22 } }
		local sign = if j == i % 3 + 1 then 1 else -1
		local sine = math.clamp(sign * r[i][k], -1, 1)
		local angles = {}
		angles[j] = math.asin(sine)
		if math.abs(sine) > 0.9999999 then
			-- Two of the axes line up here, so one angle holds the whole turn.
			angles[i] = math.atan2(sign * r[k][j], r[j][j])
			angles[k] = 0
		else
			angles[i] = math.atan2(-sign * r[j][k], r[k][k])
			angles[k] = math.atan2(-sign * r[i][j], r[i][i])
		end
		return angles[1], angles[2], angles[3]
	end
	function CFrameMethods:ToEulerAnglesXYZ()
		return self:ToEulerAngles("XYZ")
	end
	function CFrameMethods:ToEulerAnglesYXZ()
		return self:ToEulerAngles("YXZ")
	end
	CFrameMethods.ToOrientation = CFrameMethods.ToEulerAnglesYXZ

	function CFrameMethods:Lerp(goal, alpha)
		local axis, angle = (self.Rotation:Inverse() * goal.Rotation):ToAxisAngle()
		local turned = self.Rotation * CFrame.fromAxisAngle(axis, angle * alpha)
		return turned + self._at:Lerp(goal._at, alpha)
	end

	function CFrameMethods:Orthonormalize()
		local right = self.XVector.Unit
		local up = self.YVector
		up = (up - right * right:Dot(up)).Unit
		return fromColumns(self._at, right, up, right:Cross(up))
	end

	function CFrameMethods:AngleBetween(other)
		local _, angle = (self:Inverse() * other):ToAxisAngle()
		return angle
	end

	-- These take any number of values and return as many.
	for name, convert in
		{
			ToWorldSpace = function(self, other)
				return self * other
			end,
			ToObjectSpace = function(self, other)
				return self:Inverse() * other
			end,
			PointToWorldSpace = function(self, point)
				return rotate(self, point) + self._at
			end,
			PointToObjectSpace = function(self, point)
				return rotateBack(self, point - self._at)
			end,
			VectorToWorldSpace = rotate,
			VectorToObjectSpace = rotateBack,
		}
	do
		CFrameMethods[name] = function(self, first, ...)
			if select("#", ...) == 0 then
				return convert(self, first)
			end
			local values = { first, ... }
			for i, value in values do
				values[i] = convert(self, value)
			end
			return table.unpack(values)
		end
	end

	CFrameGetters.Position = function(self)
		return self._at
	end
	CFrameGetters.Rotation = function(self)
		return fromRows(ZERO, self._1, self._2, self._3)
	end
	CFrameGetters.XVector = function(self)
		return vec(self._1.x, self._2.x, self._3.x)
	end
	CFrameGetters.YVector = function(self)
		return vec(self._1.y, self._2.y, self._3.y)
	end
	CFrameGetters.ZVector = function(self)
		return vec(self._1.z, self._2.z, self._3.z)
	end
	CFrameGetters.LookVector = function(self)
		return vec(-self._1.z, -self._2.z, -self._3.z)
	end
	CFrameGetters.RightVector = CFrameGetters.XVector
	CFrameGetters.UpVector = CFrameGetters.YVector
	CFrameGetters.p = CFrameGetters.Position
	for _, axis in { "X", "Y", "Z" } do
		CFrameGetters[axis] = function(self)
			return self._at[axis]
		end
		CFrameGetters[string.lower(axis)] = CFrameGetters[axis]
	end
	-- The old names start with a small letter: cf.lookVector, cf:inverse().
	for _, name in { "LookVector", "RightVector", "UpVector" } do
		CFrameGetters[string.lower(string.sub(name, 1, 1)) .. string.sub(name, 2)] = CFrameGetters[name]
	end
	for _, name in
		{
			"Inverse",
			"Lerp",
			"ToWorldSpace",
			"ToObjectSpace",
			"PointToWorldSpace",
			"PointToObjectSpace",
			"VectorToWorldSpace",
			"VectorToObjectSpace",
			"ToAxisAngle",
			"ToEulerAnglesXYZ",
			"ToEulerAnglesYXZ",
			"ToOrientation",
		}
	do
		CFrameMethods[string.lower(string.sub(name, 1, 1)) .. string.sub(name, 2)] = CFrameMethods[name]
	end

	local function badArithmetic(operator, a, b)
		error(
			string.format("attempt to perform arithmetic (%s) on %s and %s", operator, typeOf(a), typeOf(b)),
			3
		)
	end
	function CFrameMT.__mul(self, other)
		if getmetatable(self) ~= CFrameMT then
			badArithmetic("mul", self, other)
		elseif type(other) == "vector" then
			return rotate(self, other) + self._at
		elseif getmetatable(other) ~= CFrameMT then
			badArithmetic("mul", self, other)
		end
		return fromRows(
			rotate(self, other._at) + self._at,
			rotateBack(other, self._1),
			rotateBack(other, self._2),
			rotateBack(other, self._3)
		)
	end
	function CFrameMT.__add(self, offset)
		if type(offset) ~= "vector" then
			badArithmetic("add", self, offset)
		end
		return fromRows(self._at + offset, self._1, self._2, self._3)
	end
	function CFrameMT.__sub(self, offset)
		if type(offset) ~= "vector" then
			badArithmetic("sub", self, offset)
		end
		return fromRows(self._at - offset, self._1, self._2, self._3)
	end
	function CFrameMT.__tostring(self)
		local parts = { self:GetComponents() }
		for i, part in parts do
			parts[i] = string.format("%.9g", part)
		end
		return table.concat(parts, ", ")
	end

	function CFrameMethods:FuzzyEq(other, epsilon)
		return self._at:FuzzyEq(other._at, epsilon)
			and self._1:FuzzyEq(other._1, epsilon)
			and self._2:FuzzyEq(other._2, epsilon)
			and self._3:FuzzyEq(other._3, epsilon)
	end

	CFrame.identity = fromPosition(ZERO)

	local NumberRange = {}
	local NumberRangeMT = defineType("NumberRange", { "Min", "Max" })
	function NumberRange.new(min, max)
		return table.freeze(setmetatable({ Min = float(min), Max = float(max or min) }, NumberRangeMT))
	end
	function NumberRangeMT.__tostring(self)
		return string.format("%g %g ", self.Min, self.Max)
	end

	local Rect = {}
	local RectMT, _, RectGetters = defineType("Rect", { "Min", "Max" })
	function Rect.new(minX, minY, maxX, maxY)
		local min, max
		if getmetatable(minX) == Vector2MT then
			min, max = minX, minY
		else
			min, max = Vector2.new(minX, minY), Vector2.new(maxX, maxY)
		end
		return table.freeze(setmetatable({ Min = min, Max = max }, RectMT))
	end
	RectGetters.Width = function(self)
		return self.Max.X - self.Min.X
	end
	RectGetters.Height = function(self)
		return self.Max.Y - self.Min.Y
	end
	function RectMT.__tostring(self)
		return tostring(self.Min) .. ", " .. tostring(self.Max)
	end

	local enumCache = {}
	local EnumItemMT, EnumItemMethods = defineType("EnumItem")
	function EnumItemMethods:IsA(enumName)
		return tostring(self.EnumType) == tostring(enumName)
	end
	function EnumItemMT.__tostring(self)
		return "Enum." .. tostring(self.EnumType) .. "." .. self.Name
	end

	local function getEnumType(enumName)
		local existing = enumCache[enumName]
		if existing then
			return existing
		end
		local names, values, oldNames = host.enumItems(tostring(enumName))
		if names == nil and host.strictInstances then
			error(tostring(enumName) .. ' is not a valid member of "Enums"', 3)
		end
		local list = {}
		local items = {}
		local byValue = {}
		local methods = {}

		function methods:GetEnumItems()
			return table.clone(list)
		end
		function methods:FromName(name)
			return items[name]
		end
		function methods:FromValue(value)
			return byValue[value]
		end

		local enumObj
		local function add(name, value)
			local item = table.freeze(setmetatable({ Name = name, Value = value, EnumType = enumObj }, EnumItemMT))
			table.insert(list, item)
			items[name] = item
			byValue[value] = byValue[value] or item
			return item
		end
		enumObj = table.freeze(setmetatable({}, {
			__rbxtype = "Enum",
			__tostring = function()
				return enumName
			end,
			__index = function(_, name)
				local found = items[name] or methods[name]
				if found == nil then
					if host.strictInstances then
						error(tostring(name) .. ' is not a valid member of "Enum.' .. enumName .. '"', 2)
					end
					-- An item that is newer than the Roblox version rbxtest knows.
					found = add(tostring(name), 100000 + #list)
				end
				return found
			end,
		}))
		for i, name in ipairs(names or {}) do
			add(name, values[i])
		end
		for oldName, name in pairs(oldNames or {}) do
			items[oldName] = items[name]
		end

		enumCache[enumName] = enumObj
		return enumObj
	end

	local function getEnums()
		local enums = {}
		for i, name in host.enumNames() do
			enums[i] = getEnumType(name)
		end
		return enums
	end
	local Enum = table.freeze(setmetatable({}, {
		__rbxtype = "Enums",
		__tostring = function()
			return "Enums"
		end,
		__index = function(_, enumName)
			return if enumName == "GetEnums" then getEnums else getEnumType(enumName)
		end,
	}))

	local TweenInfo = {}
	local TweenInfoMT = defineType(
		"TweenInfo",
		{ "Time", "EasingStyle", "EasingDirection", "RepeatCount", "Reverses", "DelayTime" }
	)
	function TweenInfo.new(time, easingStyle, easingDirection, repeatCount, reverses, delayTime)
		-- These need more than a TweenInfo can say.
		if easingStyle == Enum.EasingStyle.Bezier or easingStyle == Enum.EasingStyle.Spring then
			error("TweenInfo.new does not support " .. tostring(easingStyle), 0)
		end
		return table.freeze(setmetatable({
			Time = float(time or 1),
			EasingStyle = easingStyle or Enum.EasingStyle.Quad,
			EasingDirection = easingDirection or Enum.EasingDirection.Out,
			RepeatCount = repeatCount or 0,
			Reverses = reverses or false,
			DelayTime = float(delayTime or 0),
		}, TweenInfoMT))
	end
	function TweenInfoMT.__tostring(self)
		return string.format(
			"Time:%g DelayTime:%g RepeatCount:%d Reverses:%s EasingDirection:%s EasingStyle:%s",
			self.Time,
			self.DelayTime,
			self.RepeatCount,
			if self.Reverses then "True" else "False",
			self.EasingDirection.Name,
			self.EasingStyle.Name
		)
	end

	local BrickColor = {}
	local BrickColorMT, _, BrickColorGetters = defineType("BrickColor", { "Number" })
	local brickColors = {}
	-- Takes a name, a number, a Color3 or three numbers. Unknown names and numbers give
	-- "Medium stone grey", as in Roblox.
	function BrickColor.new(val, g, b)
		local key = val
		if getmetatable(val) == Color3MT then
			key = { val.R, val.G, val.B }
		elseif g ~= nil and b ~= nil then
			key = { val, g, b }
		end
		local name, number, rgb = host.brickColor(key)
		if name == nil then
			name, number, rgb = host.brickColor("Medium stone grey")
		end
		if brickColors[number] == nil then
			brickColors[number] = table.freeze(setmetatable({
				Name = name,
				Number = number,
				Color = Color3.fromRGB(rgb[1], rgb[2], rgb[3]),
			}, BrickColorMT))
		end
		return brickColors[number]
	end
	for name, colorName in
		{
			White = "White",
			Black = "Black",
			Red = "Bright red",
			Blue = "Bright blue",
			Green = "Dark green",
			Yellow = "Bright yellow",
			Gray = "Medium stone grey",
			DarkGray = "Dark stone grey",
		}
	do
		BrickColor[name] = function()
			return BrickColor.new(colorName)
		end
	end
	function BrickColor.random()
		return BrickColor.new(math.random(), math.random(), math.random())
	end
	BrickColor.Random = BrickColor.random
	for _, part in { "r", "g", "b" } do
		BrickColorGetters[part] = function(self)
			return self.Color[part]
		end
	end
	function BrickColorMT.__tostring(self)
		return self.Name
	end

	local NumberSequenceKeypoint = {}
	local NumberSequenceKeypointMT = defineType("NumberSequenceKeypoint", { "Time", "Value", "Envelope" })
	function NumberSequenceKeypoint.new(time, value, envelope)
		return table.freeze(
			setmetatable(
				{ Time = float(time), Value = float(value), Envelope = float(envelope or 0) },
				NumberSequenceKeypointMT
			)
		)
	end
	function NumberSequenceKeypointMT.__tostring(self)
		return string.format("%g %g %g ", self.Time, self.Value, self.Envelope)
	end

	local ColorSequenceKeypoint = {}
	local ColorSequenceKeypointMT = defineType("ColorSequenceKeypoint", { "Time", "Value" })
	function ColorSequenceKeypoint.new(time, color)
		return table.freeze(setmetatable({ Time = float(time), Value = color }, ColorSequenceKeypointMT))
	end
	function ColorSequenceKeypointMT.__tostring(self)
		return string.format("%g %g %g %g 0 ", self.Time, self.Value.R, self.Value.G, self.Value.B)
	end

	-- Takes one value, a start and an end value, or a list of keypoints.
	local function defineSequence(name, keypoint)
		local meta, _, getters = defineType(name, {})
		function getters.Keypoints(self)
			return table.clone(self._points)
		end
		function meta.__eq(a, b)
			return samePoints(a._points, b._points)
		end
		function meta.__tostring(self)
			local parts = {}
			for i, point in self._points do
				parts[i] = tostring(point)
			end
			return table.concat(parts)
		end
		local library = {}
		function library.new(first, last)
			local points
			if type(first) == "table" and getmetatable(first) == nil then
				points = table.clone(first)
				if #points < 2 then
					error(name .. ": requires at least 2 keypoints", 2)
				elseif points[1].Time ~= 0 or points[#points].Time ~= 1 then
					error(name .. " must start at time=0.0 and end at time=1.0", 2)
				end
				for i = 2, #points do
					if points[i].Time < points[i - 1].Time then
						error(name .. ": all keypoints must be ordered by time", 2)
					end
				end
			else
				points = { keypoint.new(0, first), keypoint.new(1, if last == nil then first else last) }
			end
			return table.freeze(setmetatable({ _points = table.freeze(points) }, meta))
		end
		return library
	end
	local NumberSequence = defineSequence("NumberSequence", NumberSequenceKeypoint)
	local ColorSequence = defineSequence("ColorSequence", ColorSequenceKeypoint)

	local Ray = {}
	local RayMT, RayMethods, RayGetters = defineType("Ray", { "Origin", "Direction" })
	function Ray.new(origin, direction)
		return table.freeze(setmetatable({
			Origin = origin or Vector3.zero,
			Direction = direction or Vector3.zero,
		}, RayMT))
	end
	RayGetters.Unit = function(self)
		return Ray.new(self.Origin, self.Direction.Unit)
	end
	function RayMethods:ClosestPoint(point)
		local direction = self.Direction.Unit
		return self.Origin + direction * math.max(0, direction:Dot(point - self.Origin))
	end
	function RayMethods:Distance(point)
		return (self:ClosestPoint(point) - point).Magnitude
	end
	function RayMT.__tostring(self)
		return "{" .. tostring(self.Origin) .. "}, {" .. tostring(self.Direction) .. "}"
	end

	local function defineFilterParams(name, defaults)
		local meta, methods = defineType(name)
		function methods:AddToFilter(instances)
			local filter = table.clone(self.FilterDescendantsInstances)
			if typeOf(instances) == "Instance" then
				table.insert(filter, instances)
			else
				table.move(instances, 1, #instances, #filter + 1, filter)
			end
			self.FilterDescendantsInstances = filter
		end
		return {
			new = function()
				local params = table.clone(defaults)
				params.FilterDescendantsInstances = {}
				params.FilterType = Enum.RaycastFilterType.Exclude
				params.CollisionGroup = "Default"
				params.RespectCanCollide = false
				params.BruteForceAllSlow = false
				return setmetatable(params, meta)
			end,
		}
	end
	local RaycastParams = defineFilterParams("RaycastParams", { IgnoreWater = false })
	local OverlapParams = defineFilterParams("OverlapParams", { MaxParts = 0, Tolerance = 0 })

	local Region3 = {}
	local Region3MT, Region3Methods = defineType("Region3", { "CFrame", "Size" })
	function Region3.new(min, max)
		return table.freeze(setmetatable({ CFrame = CFrame.new((min + max) * 0.5), Size = max - min }, Region3MT))
	end
	function Region3Methods:ExpandToGrid(resolution)
		local center, half = self.CFrame.Position, self.Size / 2
		return Region3.new(
			((center - half) / resolution):Floor() * resolution,
			((center + half) / resolution):Ceil() * resolution
		)
	end
	function Region3MT.__tostring(self)
		return tostring(self.CFrame) .. "; " .. tostring(self.Size)
	end

	-- The generator behind Luau's `math.random` (PCG32), with its 64-bit state in two halves.
	local TWO_32 = 4294967296
	local function multiply32(a, b)
		return (a * (b // 65536) % 65536 * 65536 + a * (b % 65536)) % TWO_32
	end
	local function nextBits(state)
		local high, low = state._high, state._low
		local upper = low * 0x4C95
		local lower = upper % 65536 * 65536 + low * 0x7F2D + 105
		state._low = lower % TWO_32
		state._high = (lower // TWO_32 + upper // 65536 + multiply32(high, 0x4C957F2D) + multiply32(low, 0x5851F42D))
			% TWO_32
		local mixedLow = bit32.bxor(low, bit32.rshift(low, 18), bit32.lshift(high, 14))
		local mixedHigh = bit32.bxor(high, bit32.rshift(high, 18))
		return bit32.rrotate(
			bit32.bor(bit32.rshift(mixedLow, 27), bit32.lshift(mixedHigh, 5)),
			bit32.rshift(high, 27)
		)
	end

	local Random = {}
	local RandomMT, RandomMethods = defineType("Random")
	function Random.new(seed)
		local whole = if seed ~= nil then math.floor(seed) else math.random(0, 2147483646)
		local state = setmetatable({ _high = 0, _low = 105 }, RandomMT)
		local low = whole % TWO_32 + 105
		state._low = low % TWO_32
		state._high = (whole // TWO_32 + low // TWO_32) % TWO_32
		nextBits(state)
		return state
	end

	function RandomMethods:NextNumber(min, max)
		local low = nextBits(self)
		local number = (nextBits(self) * TWO_32 + low) / (TWO_32 * TWO_32)
		return if min == nil then number else min + number * ((max or 1) - min)
	end

	function RandomMethods:NextInteger(min, max)
		assert(type(min) == "number" and type(max) == "number", "Random:NextInteger expects two numbers")
		local first, last = math.floor(min), math.floor(max)
		if last < first then
			error("invalid argument #2 to 'NextInteger' (interval is empty)", 2)
		end
		local count = last - first + 1
		local bits = nextBits(self)
		return first + (count * (bits // 65536) + count * (bits % 65536) // 65536) // 65536
	end

	function RandomMethods:NextUnitVector()
		local z = self:NextNumber(-1, 1)
		local theta = self:NextNumber(0, math.pi * 2)
		local r = math.sqrt(math.max(0, 1 - z * z))
		return vec(r * math.cos(theta), r * math.sin(theta), z)
	end

	function RandomMethods:Shuffle(tbl)
		for i = #tbl, 2, -1 do
			local j = self:NextInteger(1, i)
			tbl[i], tbl[j] = tbl[j], tbl[i]
		end
	end

	function RandomMethods:Clone()
		return setmetatable({ _high = self._high, _low = self._low }, RandomMT)
	end

	-- `DateTime.now` comes from the sandbox, which has its own clock.
	local DateTime = {}
	local DateTimeMT, DateTimeMethods, DateTimeGetters = defineType("DateTime", { "UnixTimestampMillis" })

	local function makeDateTime(millis)
		return table.freeze(setmetatable({ UnixTimestampMillis = math.floor(millis) }, DateTimeMT))
	end
	DateTimeGetters.UnixTimestamp = function(self)
		return self.UnixTimestampMillis // 1000
	end

	function DateTime.fromUnixTimestamp(sec)
		return makeDateTime((tonumber(sec) or 0) * 1000)
	end

	function DateTime.fromUnixTimestampMillis(ms)
		return makeDateTime(tonumber(ms) or 0)
	end

	-- `os.date` and `os.time` fail for some dates, depending on the platform, so the calendar is computed here.
	local function civilFromUnix(seconds)
		local days = math.floor(seconds / 86400)
		local rest = seconds - days * 86400
		local shifted = days + 719468
		local era = math.floor(shifted / 146097)
		local dayOfEra = shifted - era * 146097
		local yearOfEra = (dayOfEra - dayOfEra // 1460 + dayOfEra // 36524 - dayOfEra // 146096) // 365
		local dayOfYear = dayOfEra - (365 * yearOfEra + yearOfEra // 4 - yearOfEra // 100)
		local shiftedMonth = (5 * dayOfYear + 2) // 153
		local month = if shiftedMonth < 10 then shiftedMonth + 3 else shiftedMonth - 9
		return {
			year = yearOfEra + era * 400 + (if month <= 2 then 1 else 0),
			month = month,
			day = dayOfYear - (153 * shiftedMonth + 2) // 5 + 1,
			hour = rest // 3600,
			min = rest % 3600 // 60,
			sec = rest % 60,
			-- 1 is Sunday; 1970-01-01 was a Thursday.
			weekday = (days + 4) % 7 + 1,
		}
	end

	local function unixFromCivil(y, mo, d, h, mi, s)
		local year = if mo <= 2 then y - 1 else y
		local era = year // 400
		local yearOfEra = year - era * 400
		local dayOfYear = (153 * (if mo > 2 then mo - 3 else mo + 9) + 2) // 5 + d - 1
		local dayOfEra = yearOfEra * 365 + yearOfEra // 4 - yearOfEra // 100 + dayOfYear
		return (era * 146097 + dayOfEra - 719468) * 86400 + h * 3600 + mi * 60 + s
	end

	local function isValidDate(y, mo, d, h, mi, s)
		if mo < 1 or mo > 12 or d < 1 or h < 0 or h > 23 or mi < 0 or mi > 59 or s < 0 or s > 59 then
			return false
		end
		local isLeap = y % 4 == 0 and (y % 100 ~= 0 or y % 400 == 0)
		local daysInMonth = { 31, if isLeap then 29 else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 }
		return d <= daysInMonth[mo]
	end

	-- The sandbox lives in UTC, so local time and universal time are the same.
	function DateTime.fromUniversalTime(year, month, day, hour, minute, second, millisecond)
		local y, mo, d = year or 1970, month or 1, day or 1
		local h, mi, s, ms = hour or 0, minute or 0, second or 0, millisecond or 0
		if not isValidDate(y, mo, d, h, mi, s) or ms < 0 or ms > 999 then
			error("Invalid date", 2)
		end
		return makeDateTime(unixFromCivil(y, mo, d, h, mi, s) * 1000 + ms)
	end
	DateTime.fromLocalTime = DateTime.fromUniversalTime

	function DateTime.fromIsoDate(iso)
		local y, mo, d, h, mi, s, rest = string.match(iso, "^(%d+)%-(%d+)%-(%d+)[T ](%d+):(%d+):(%d+)(.*)$")
		if y == nil then
			y, mo, d = string.match(iso, "^(%d+)%-(%d+)%-(%d+)$")
			h, mi, s, rest = "0", "0", "0", ""
		end
		if y == nil then
			return nil
		end
		y, mo, d, h, mi, s = tonumber(y), tonumber(mo), tonumber(d), tonumber(h), tonumber(mi), tonumber(s)
		local fraction, zone = string.match(rest, "^(%.?%d*)(.*)$")
		local sign, zoneHours, zoneMinutes = string.match(zone, "^([%+%-])(%d%d):?(%d%d)$")
		if not isValidDate(y, mo, d, h, mi, s) or (zone ~= "" and zone ~= "Z" and sign == nil) then
			return nil
		end
		local seconds = unixFromCivil(y, mo, d, h, mi, s)
		if sign then
			local offset = tonumber(zoneHours) * 3600 + tonumber(zoneMinutes) * 60
			seconds -= if sign == "+" then offset else -offset
		end
		return makeDateTime(seconds * 1000 + math.floor((tonumber("0" .. fraction) or 0) * 1000 + 0.5))
	end

	function DateTimeMethods:ToIsoDate()
		local d = civilFromUnix(self.UnixTimestamp)
		return string.format("%04d-%02d-%02dT%02d:%02d:%02dZ", d.year, d.month, d.day, d.hour, d.min, d.sec)
	end

	function DateTimeMethods:ToUniversalTime()
		local d = civilFromUnix(self.UnixTimestamp)
		return {
			Year = d.year,
			Month = d.month,
			Day = d.day,
			Hour = d.hour,
			Minute = d.min,
			Second = d.sec,
			Millisecond = self.UnixTimestampMillis % 1000,
		}
	end
	DateTimeMethods.ToLocalTime = DateTimeMethods.ToUniversalTime

	local MONTHS = {
		"January", "February", "March", "April", "May", "June",
		"July", "August", "September", "October", "November", "December",
	}
	local WEEKDAYS = { "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday" }
	local LONG_FORMATS = {
		LT = "h:mm A",
		LTS = "h:mm:ss A",
		L = "MM/DD/YYYY",
		LL = "MMMM D, YYYY",
		LLL = "MMMM D, YYYY h:mm A",
		LLLL = "dddd, MMMM D, YYYY h:mm A",
		l = "M/D/YYYY",
		ll = "MMM D, YYYY",
		lll = "MMM D, YYYY h:mm A",
		llll = "ddd, MMM D, YYYY h:mm A",
	}
	-- Longer tokens first: MMMM is not twice MM.
	local TOKENS = {
		"LLLL", "LLL", "LTS", "LL", "LT", "L", "llll", "lll", "ll", "l",
		"YYYY", "YY", "MMMM", "MMM", "MM", "M", "DDDD", "DDD", "DD", "Do", "D", "dddd", "ddd", "dd", "d",
		"HH", "H", "hh", "h", "mm", "m", "ss", "s", "SSS", "A", "a", "ZZ", "Z", "X", "x",
	}
	local function formatToken(token, d, millis)
		local hour12 = (d.hour + 11) % 12 + 1
		if token == "YYYY" then
			return string.format("%04d", d.year)
		elseif token == "YY" then
			return string.format("%02d", d.year % 100)
		elseif token == "MMMM" then
			return MONTHS[d.month]
		elseif token == "MMM" then
			return string.sub(MONTHS[d.month], 1, 3)
		elseif token == "MM" or token == "M" then
			return string.format(if token == "MM" then "%02d" else "%d", d.month)
		elseif token == "DDDD" or token == "DDD" then
			local dayOfYear = (unixFromCivil(d.year, d.month, d.day, 0, 0, 0) - unixFromCivil(d.year, 1, 1, 0, 0, 0))
				// 86400
			return string.format(if token == "DDDD" then "%03d" else "%d", dayOfYear + 1)
		elseif token == "DD" or token == "D" then
			return string.format(if token == "DD" then "%02d" else "%d", d.day)
		elseif token == "Do" then
			local last = if d.day // 10 == 1 then 0 else d.day % 10
			return d.day .. (if last == 1 then "st" elseif last == 2 then "nd" elseif last == 3 then "rd" else "th")
		elseif token == "dddd" then
			return WEEKDAYS[d.weekday]
		elseif token == "ddd" or token == "dd" then
			return string.sub(WEEKDAYS[d.weekday], 1, #token)
		elseif token == "d" then
			return tostring(d.weekday - 1)
		elseif token == "HH" or token == "H" then
			return string.format(if token == "HH" then "%02d" else "%d", d.hour)
		elseif token == "hh" or token == "h" then
			return string.format(if token == "hh" then "%02d" else "%d", hour12)
		elseif token == "mm" or token == "m" then
			return string.format(if token == "mm" then "%02d" else "%d", d.min)
		elseif token == "ss" or token == "s" then
			return string.format(if token == "ss" then "%02d" else "%d", d.sec)
		elseif token == "SSS" then
			return string.format("%03d", millis % 1000)
		elseif token == "A" then
			return if d.hour < 12 then "AM" else "PM"
		elseif token == "a" then
			return if d.hour < 12 then "am" else "pm"
		elseif token == "ZZ" then
			return "+0000"
		elseif token == "Z" then
			return "+00:00"
		elseif token == "X" then
			return tostring(millis // 1000)
		end
		return tostring(millis)
	end
	-- Month and day names are always English, whatever the locale.
	local function formatDate(format, d, millis)
		local out = {}
		local at = 1
		while at <= #format do
			local escaped = string.match(format, "^%[([^%]]*)%]", at)
			local found = nil
			if escaped == nil then
				for _, token in TOKENS do
					if string.sub(format, at, at + #token - 1) == token then
						found = token
						break
					end
				end
			end
			if escaped then
				table.insert(out, escaped)
				at += #escaped + 2
			elseif found then
				local long = LONG_FORMATS[found]
				table.insert(out, if long then formatDate(long, d, millis) else formatToken(found, d, millis))
				at += #found
			else
				table.insert(out, string.sub(format, at, at))
				at += 1
			end
		end
		return table.concat(out)
	end
	function DateTimeMethods:FormatUniversalTime(format, _locale)
		return formatDate(format, civilFromUnix(self.UnixTimestamp), self.UnixTimestampMillis)
	end
	DateTimeMethods.FormatLocalTime = DateTimeMethods.FormatUniversalTime
	function DateTimeMT.__tostring(self)
		return tostring(self.UnixTimestampMillis)
	end

	local Path2DControlPoint = {}
	local Path2DControlPointMT = defineType("Path2DControlPoint", { "Position", "LeftTangent", "RightTangent" })
	function Path2DControlPoint.new(position, leftTangent, rightTangent)
		return setmetatable({
			Position = position or UDim2.new(),
			LeftTangent = leftTangent or UDim2.new(),
			RightTangent = rightTangent or UDim2.new(),
		}, Path2DControlPointMT)
	end

	local Font = {}
	local FontMT, _, FontGetters = defineType("Font", { "Family", "Weight", "Style" })
	function Font.new(family, weight, style)
		return setmetatable({
			Family = family or "rbxasset://fonts/families/SourceSansPro.json",
			Weight = weight or Enum.FontWeight.Regular,
			Style = style or Enum.FontStyle.Normal,
		}, FontMT)
	end
	FontGetters.Bold = function(self)
		return self.Weight.Value >= Enum.FontWeight.SemiBold.Value
	end
	function FontMT.__newindex(self, key, value)
		if key ~= "Bold" then
			error(tostring(key) .. " is not a valid member of Font", 2)
		end
		self.Weight = if value then Enum.FontWeight.Bold else Enum.FontWeight.Regular
	end
	local FONT_FAMILIES = {
		Legacy = "LegacyArial", SourceSans = "SourceSansPro", Bodoni = "AccanthisADFStd", Garamond = "Guru",
		Cartoon = "ComicNeueAngular", Code = "Inconsolata", Highway = "HighwayGothic", SciFi = "Zekton",
		Arcade = "PressStart2P", Fantasy = "Balthazar", Antique = "RomanAntique", Gotham = "GothamSSm",
	}
	-- "ExtraBold" also ends with "Bold", so it comes first.
	local FONT_ENDINGS = {
		{ "ExtraBold", "ExtraBold" }, { "Semibold", "SemiBold" }, { "Bold", "Bold" },
		{ "Medium", "Medium" }, { "Light", "Light" }, { "Black", "Heavy" },
	}
	function Font.fromEnum(font)
		local name, weight, style = font.Name, nil, nil
		for _, ending in FONT_ENDINGS do
			local base = string.match(name, "^(.+)" .. ending[1] .. "$")
			if base then
				name, weight = base, Enum.FontWeight[ending[2]]
				break
			end
		end
		if string.match(name, "Italic$") then
			name, style = string.sub(name, 1, -7), Enum.FontStyle.Italic
		end
		return Font.new("rbxasset://fonts/families/" .. (FONT_FAMILIES[name] or name) .. ".json", weight, style)
	end
	function Font.fromName(name, weight, style)
		return Font.new("rbxasset://fonts/families/" .. tostring(name) .. ".json", weight, style)
	end
	function Font.fromId(id, weight, style)
		return Font.new("rbxassetid://" .. tostring(id), weight, style)
	end
	function FontMT.__tostring(self)
		return string.format(
			"Font { Family = %s, Weight = %s, Style = %s }",
			self.Family,
			self.Weight.Name,
			self.Style.Name
		)
	end

	local PhysicalProperties = {}
	local PhysicalPropertiesMT = defineType(
		"PhysicalProperties",
		{ "Density", "Friction", "Elasticity", "FrictionWeight", "ElasticityWeight" }
	)
	-- Density, friction and elasticity of the materials that differ from plastic.
	local MATERIALS = {
		Brick = { 1.922, 0.8, 0.15 },
		Cobblestone = { 2.691, 0.5, 0.17 },
		Concrete = { 2.403, 0.7, 0.2 },
		CorrodedMetal = { 7.85, 0.7, 0.2 },
		DiamondPlate = { 7.85, 0.35, 0.25 },
		Fabric = { 0.7, 0.35, 0.05 },
		Foil = { 2.7, 0.4, 0.25 },
		ForceField = { 2.403, 0.25, 0.2 },
		Glass = { 2.403, 0.25, 0.2 },
		Granite = { 2.691, 0.4, 0.2 },
		Grass = { 0.9, 0.4, 0.1 },
		Ice = { 0.919, 0.02, 0.15 },
		Marble = { 2.563, 0.2, 0.17 },
		Metal = { 7.85, 0.4, 0.25 },
		Neon = { 0.7, 0.3, 0.2 },
		Pebble = { 2.403, 0.4, 0.17 },
		Sand = { 1.602, 0.5, 0.05 },
		Slate = { 2.691, 0.4, 0.2 },
		SmoothPlastic = { 0.7, 0.2, 0.5 },
		Wood = { 0.35, 0.48, 0.2 },
		WoodPlanks = { 0.35, 0.48, 0.2 },
	}
	-- Takes a material, or three or five numbers.
	function PhysicalProperties.new(density, friction, elasticity, frictionWeight, elasticityWeight)
		if typeOf(density) == "EnumItem" then
			local material = MATERIALS[density.Name] or { 0.7, 0.3, 0.5 }
			density, friction, elasticity = material[1], material[2], material[3]
		end
		return table.freeze(setmetatable({
			Density = float(density or 0.7),
			Friction = float(friction or 0.3),
			Elasticity = float(elasticity or 0.5),
			FrictionWeight = float(frictionWeight or 1),
			ElasticityWeight = float(elasticityWeight or 1),
		}, PhysicalPropertiesMT))
	end

	-- A set of names: Faces and Axes take enum items and have one boolean for each name.
	local function defineFlags(typeName, names)
		local meta = defineType(typeName, names)
		function meta.__tostring(self)
			local on = {}
			for _, name in names do
				if self[name] then
					table.insert(on, name)
				end
			end
			return table.concat(on, ", ")
		end
		return meta
	end
	local FACES = { "Top", "Bottom", "Left", "Right", "Back", "Front" }
	local FACE_AXES = { Top = "Y", Bottom = "Y", Left = "X", Right = "X", Back = "Z", Front = "Z" }
	local Faces = {}
	local FacesMT = defineFlags("Faces", FACES)
	function Faces.new(...)
		local out = {}
		for _, face in FACES do
			out[face] = false
		end
		for _, item in { ... } do
			if typeOf(item) == "EnumItem" and out[item.Name] ~= nil then
				out[item.Name] = true
			end
		end
		return table.freeze(setmetatable(out, FacesMT))
	end

	local Axes = {}
	local AxesMT, AXES = defineFlags("Axes", { "X", "Y", "Z" }), { "X", "Y", "Z" }
	function Axes.new(...)
		local out = {}
		for _, axis in AXES do
			out[axis] = false
		end
		for _, item in { ... } do
			local axis = if typeOf(item) == "EnumItem" then FACE_AXES[item.Name] or item.Name else nil
			if axis ~= nil and out[axis] ~= nil then
				out[axis] = true
			end
		end
		for face, axis in FACE_AXES do
			out[face] = out[axis]
		end
		return table.freeze(setmetatable(out, AxesMT))
	end

	function Vector3.FromNormalId(face)
		local axis = Vector3[string.lower(FACE_AXES[face.Name]) .. "Axis"]
		local isPositive = face.Name == "Top" or face.Name == "Right" or face.Name == "Back"
		return if isPositive then axis else -axis
	end
	function Vector3.FromAxis(axis)
		return Vector3[string.lower(axis.Name) .. "Axis"]
	end
	Vector3.fromNormalId = Vector3.FromNormalId
	Vector3.fromAxis = Vector3.FromAxis

	local PathWaypoint = {}
	local PathWaypointMT = defineType("PathWaypoint", { "Position", "Action", "Label" })
	function PathWaypoint.new(position, action, label)
		return table.freeze(setmetatable({
			Position = position or Vector3.zero,
			Action = action or Enum.PathWaypointAction.Walk,
			Label = label or "",
		}, PathWaypointMT))
	end

	local function defineCurveKey(name, zero)
		local meta = defineType(name, { "Time", "Value", "Interpolation", "LeftTangent", "RightTangent" })
		return {
			new = function(time, value, interpolation)
				return setmetatable({
					Time = time or 0,
					Value = if value == nil then zero else value,
					Interpolation = interpolation or Enum.KeyInterpolationMode.Cubic,
					LeftTangent = 0,
					RightTangent = 0,
				}, meta)
			end,
		}
	end
	local FloatCurveKey = defineCurveKey("FloatCurveKey", 0)
	local RotationCurveKey = defineCurveKey("RotationCurveKey", CFrame.identity)
	local ValueCurveKey = defineCurveKey("ValueCurveKey", 0)

	local CatalogSearchParams = {}
	local CatalogSearchParamsMT = defineType("CatalogSearchParams")
	function CatalogSearchParams.new()
		return setmetatable({
			SearchKeyword = "",
			MinPrice = 0,
			MaxPrice = 2147483647,
			SortType = Enum.CatalogSortType.Relevance,
			SortAggregation = Enum.CatalogSortAggregation.AllTime,
			CategoryFilter = Enum.CatalogCategoryFilter.None,
			SalesTypeFilter = Enum.SalesTypeFilter.All,
			BundleTypes = {},
			AssetTypes = {},
			IncludeOffSale = false,
			CreatorName = "",
			CreatorType = Enum.CreatorTypeFilter.All,
			CreatorId = 0,
			Limit = 30,
		}, CatalogSearchParamsMT)
	end

	local SecurityCapabilities = {}
	local SecurityCapabilitiesMT, SecurityCapabilitiesMethods = defineType("SecurityCapabilities")
	function SecurityCapabilitiesMethods:Contains()
		return true
	end
	function SecurityCapabilities.new()
		return setmetatable({}, SecurityCapabilitiesMT)
	end
	SecurityCapabilities.fromCurrent = SecurityCapabilities.new

	local DockWidgetPluginGuiInfo = {}
	local DockWidgetPluginGuiInfoMT = defineType("DockWidgetPluginGuiInfo")
	function DockWidgetPluginGuiInfo.new(dockState, enabled, override, floatX, floatY, minWidth, minHeight)
		return setmetatable({
			InitialDockState = dockState or Enum.InitialDockState.Right,
			InitialEnabled = enabled or false,
			InitialEnabledShouldOverrideRestore = override or false,
			FloatingXSize = floatX or 0,
			FloatingYSize = floatY or 0,
			MinWidth = minWidth or 0,
			MinHeight = minHeight or 0,
		}, DockWidgetPluginGuiInfoMT)
	end

	-- Tables that Roblox shares between actors. All code of a sandbox runs in one VM, so the
	-- data sits in a normal table.
	local SharedTable = {}
	local sharedData = setmetatable({}, { __mode = "k" })
	local sharedFrozen = setmetatable({}, { __mode = "k" })
	local SharedTableMT = {
		__rbxtype = "SharedTable",
		__index = function(self, key)
			return sharedData[self][key]
		end,
		__iter = function(self)
			return next, table.clone(sharedData[self])
		end,
		__len = function(self)
			return #sharedData[self]
		end,
	}
	local function toShared(value)
		local kind = typeOf(value)
		if kind == "table" then
			return SharedTable.new(value)
		elseif kind == "function" or kind == "thread" then
			error("Cannot store " .. kind .. " in a SharedTable", 3)
		end
		return value
	end
	function SharedTableMT.__newindex(self, key, value)
		if sharedFrozen[self] then
			error("attempt to modify a frozen SharedTable", 2)
		elseif type(key) ~= "string" and type(key) ~= "number" then
			error("SharedTable keys must be strings or numbers", 2)
		end
		sharedData[self][key] = toShared(value)
	end
	function SharedTable.new(source)
		local shared = setmetatable({}, SharedTableMT)
		sharedData[shared] = {}
		for key, value in source or {} do
			shared[key] = value
		end
		return shared
	end
	function SharedTable.clear(shared)
		if sharedFrozen[shared] then
			error("attempt to modify a frozen SharedTable", 2)
		end
		table.clear(sharedData[shared])
	end
	function SharedTable.clone(shared, deep)
		local copy = SharedTable.new()
		for key, value in shared do
			copy[key] = if deep and typeOf(value) == "SharedTable" then SharedTable.clone(value, true) else value
		end
		return copy
	end
	function SharedTable.cloneAndFreeze(shared, deep)
		local copy = SharedTable.new()
		for key, value in shared do
			copy[key] = if deep and typeOf(value) == "SharedTable" then SharedTable.cloneAndFreeze(value, true) else value
		end
		sharedFrozen[copy] = true
		return copy
	end
	function SharedTable.increment(shared, key, delta)
		local old = shared[key] or 0
		shared[key] = old + delta
		return old
	end
	function SharedTable.isFrozen(shared)
		return sharedFrozen[shared] == true
	end
	function SharedTable.size(shared)
		local count = 0
		for _ in shared do
			count += 1
		end
		return count
	end
	function SharedTable.update(shared, key, fn)
		shared[key] = fn(shared[key])
	end

	local Content = {}
	local ContentMT, _, ContentGetters = defineType("Content", { "Uri", "Object", "SourceType" })
	local function createContent(sourceType, uri, object)
		return table.freeze(setmetatable({ SourceType = sourceType, _uri = uri, _object = object }, ContentMT))
	end
	-- `rawget`: only one of the two is there.
	ContentGetters.Uri = function(self)
		return rawget(self, "_uri")
	end
	ContentGetters.Object = function(self)
		return rawget(self, "_object")
	end
	function ContentMT.__tostring(self)
		return self.Uri or tostring(self.Object or "")
	end
	Content.none = createContent(Enum.ContentSourceType.None)
	function Content.fromUri(uri)
		return if uri == "" then Content.none else createContent(Enum.ContentSourceType.Uri, uri)
	end
	function Content.fromAssetId(id)
		return Content.fromUri("rbxassetid://" .. tostring(id))
	end
	function Content.fromObject(object)
		return createContent(Enum.ContentSourceType.Object, nil, object)
	end

	-- Reads values that Rust sends: { __type = name, v = parts }. See variant_to_json.
	local readers = {
		Number = function(text)
			return if text == "NaN" then 0 / 0 elseif text == "-inf" then -math.huge else math.huge
		end,
		Vector3 = Vector3.new,
		Vector2 = Vector2.new,
		Color3 = Color3.new,
		Color3uint8 = Color3.fromRGB,
		BrickColor = BrickColor.new,
		CFrame = CFrame.new,
		UDim = UDim.new,
		UDim2 = UDim2.new,
		NumberRange = NumberRange.new,
		Rect = Rect.new,
		Content = Content.fromUri,
		Enum = function(enumName, item)
			local enum = Enum[enumName]
			return if type(item) == "number" then enum:FromValue(item) else enum:FromName(item)
		end,
		Font = function(family, weight, style)
			return Font.new(family, Enum.FontWeight:FromValue(weight), Enum.FontStyle:FromValue(style))
		end,
		NumberSequence = function(...)
			local points = { ... }
			for i, point in ipairs(points) do
				points[i] = NumberSequenceKeypoint.new(table.unpack(point))
			end
			return NumberSequence.new(points)
		end,
		ColorSequence = function(...)
			local points = { ... }
			for i, point in ipairs(points) do
				points[i] = ColorSequenceKeypoint.new(point[1], Color3.new(point[2], point[3], point[4]))
			end
			return ColorSequence.new(points)
		end,
	}
	function DataTypes.deserialize(value)
		if type(value) ~= "table" then
			return value
		end
		local reader = readers[value.__type]
		return if reader then reader(table.unpack(value.v)) else value
	end

	-- The types that sandbox code sees as globals.
	DataTypes.globals = {
		Content = Content,
		Vector3 = Vector3,
		Vector2 = Vector2,
		Vector3int16 = Vector3int16,
		Vector2int16 = Vector2int16,
		Region3int16 = Region3int16,
		CFrame = CFrame,
		Color3 = Color3,
		UDim = UDim,
		UDim2 = UDim2,
		NumberRange = NumberRange,
		Rect = Rect,
		TweenInfo = TweenInfo,
		Enum = Enum,
		BrickColor = BrickColor,
		NumberSequence = NumberSequence,
		NumberSequenceKeypoint = NumberSequenceKeypoint,
		ColorSequence = ColorSequence,
		ColorSequenceKeypoint = ColorSequenceKeypoint,
		Ray = Ray,
		RaycastParams = RaycastParams,
		OverlapParams = OverlapParams,
		Region3 = Region3,
		Random = Random,
		DateTime = DateTime,
		Path2DControlPoint = Path2DControlPoint,
		Font = Font,
		PhysicalProperties = PhysicalProperties,
		Faces = Faces,
		Axes = Axes,
		PathWaypoint = PathWaypoint,
		FloatCurveKey = FloatCurveKey,
		RotationCurveKey = RotationCurveKey,
		ValueCurveKey = ValueCurveKey,
		CatalogSearchParams = CatalogSearchParams,
		SecurityCapabilities = SecurityCapabilities,
		DockWidgetPluginGuiInfo = DockWidgetPluginGuiInfo,
		SharedTable = SharedTable,
	}
	for name, library in DataTypes.globals do
		DataTypes[name] = library
	end

	return DataTypes
end
