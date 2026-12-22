return function(scheduler)
	local DataTypes = {}

	local Vector3MT = { __rbxtype = "Vector3" }
	local Vector3 = {}

	function Vector3.new(x, y, z)
		return setmetatable({
			X = x or 0,
			Y = y or 0,
			Z = z or 0,
		}, Vector3MT)
	end

	function Vector3MT:__index(key)
		if key == "x" then
			return self.X
		elseif key == "y" then
			return self.Y
		elseif key == "z" then
			return self.Z
		elseif key == "Magnitude" then
			return math.sqrt(self.X * self.X + self.Y * self.Y + self.Z * self.Z)
		elseif key == "Unit" then
			local m = self.Magnitude
			if m == 0 then
				return Vector3.new(0, 0, 0)
			end
			return Vector3.new(self.X / m, self.Y / m, self.Z / m)
		end
		return Vector3[key]
	end

	function Vector3:Dot(other)
		return self.X * other.X + self.Y * other.Y + self.Z * other.Z
	end

	function Vector3:Cross(other)
		return Vector3.new(
			self.Y * other.Z - self.Z * other.Y,
			self.Z * other.X - self.X * other.Z,
			self.X * other.Y - self.Y * other.X
		)
	end

	function Vector3:Lerp(goal, alpha)
		return Vector3.new(
			self.X + (goal.X - self.X) * alpha,
			self.Y + (goal.Y - self.Y) * alpha,
			self.Z + (goal.Z - self.Z) * alpha
		)
	end

	function Vector3:FuzzyEq(other, eps)
		local e = eps or 1e-5
		return math.abs(self.X - other.X) <= e
			and math.abs(self.Y - other.Y) <= e
			and math.abs(self.Z - other.Z) <= e
	end

	function Vector3MT:__add(other)
		return Vector3.new(self.X + other.X, self.Y + other.Y, self.Z + other.Z)
	end
	function Vector3MT:__sub(other)
		return Vector3.new(self.X - other.X, self.Y - other.Y, self.Z - other.Z)
	end
	function Vector3MT:__unm()
		return Vector3.new(-self.X, -self.Y, -self.Z)
	end
	function Vector3MT:__mul(other)
		if type(self) == "number" then
			return Vector3.new(self * other.X, self * other.Y, self * other.Z)
		elseif type(other) == "number" then
			return Vector3.new(self.X * other, self.Y * other, self.Z * other)
		end
		return Vector3.new(self.X * other.X, self.Y * other.Y, self.Z * other.Z)
	end
	function Vector3MT:__div(other)
		if type(other) == "number" then
			return Vector3.new(self.X / other, self.Y / other, self.Z / other)
		end
		return Vector3.new(self.X / other.X, self.Y / other.Y, self.Z / other.Z)
	end
	function Vector3MT:__eq(other)
		return getmetatable(other) == Vector3MT
			and self.X == other.X
			and self.Y == other.Y
			and self.Z == other.Z
	end
	function Vector3MT:__tostring()
		return string.format("%g, %g, %g", self.X, self.Y, self.Z)
	end

	Vector3.zero = Vector3.new(0, 0, 0)
	Vector3.one = Vector3.new(1, 1, 1)
	Vector3.xAxis = Vector3.new(1, 0, 0)
	Vector3.yAxis = Vector3.new(0, 1, 0)
	Vector3.zAxis = Vector3.new(0, 0, 1)

	local Vector2MT = { __rbxtype = "Vector2" }
	local Vector2 = {}

	function Vector2.new(x, y)
		return setmetatable({ X = x or 0, Y = y or 0 }, Vector2MT)
	end

	function Vector2MT:__index(key)
		if key == "x" then
			return self.X
		elseif key == "y" then
			return self.Y
		elseif key == "Magnitude" then
			return math.sqrt(self.X * self.X + self.Y * self.Y)
		elseif key == "Unit" then
			local m = self.Magnitude
			if m == 0 then
				return Vector2.new(0, 0)
			end
			return Vector2.new(self.X / m, self.Y / m)
		end
		return Vector2[key]
	end

	function Vector2:Dot(other)
		return self.X * other.X + self.Y * other.Y
	end

	function Vector2:Lerp(goal, alpha)
		return Vector2.new(
			self.X + (goal.X - self.X) * alpha,
			self.Y + (goal.Y - self.Y) * alpha
		)
	end

	function Vector2:FuzzyEq(other, eps)
		local e = eps or 1e-5
		return math.abs(self.X - other.X) <= e and math.abs(self.Y - other.Y) <= e
	end

	function Vector2MT:__add(other)
		return Vector2.new(self.X + other.X, self.Y + other.Y)
	end
	function Vector2MT:__sub(other)
		return Vector2.new(self.X - other.X, self.Y - other.Y)
	end
	function Vector2MT:__mul(other)
		if type(self) == "number" then
			return Vector2.new(self * other.X, self * other.Y)
		elseif type(other) == "number" then
			return Vector2.new(self.X * other, self.Y * other)
		end
		return Vector2.new(self.X * other.X, self.Y * other.Y)
	end
	function Vector2MT:__div(other)
		if type(other) == "number" then
			return Vector2.new(self.X / other, self.Y / other)
		end
		return Vector2.new(self.X / other.X, self.Y / other.Y)
	end
	function Vector2MT:__eq(other)
		return getmetatable(other) == Vector2MT and self.X == other.X and self.Y == other.Y
	end
	function Vector2MT:__tostring()
		return string.format("%g, %g", self.X, self.Y)
	end

	Vector2.zero = Vector2.new(0, 0)
	Vector2.one = Vector2.new(1, 1)

	local Color3MT = { __rbxtype = "Color3" }
	local Color3 = {}

	function Color3.new(r, g, b)
		return setmetatable({ R = r or 0, G = g or 0, B = b or 0 }, Color3MT)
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
		local clean = string.gsub(hex, "^#", "")
		local r = tonumber(string.sub(clean, 1, 2), 16) or 0
		local g = tonumber(string.sub(clean, 3, 4), 16) or 0
		local b = tonumber(string.sub(clean, 5, 6), 16) or 0
		return Color3.fromRGB(r, g, b)
	end

	function Color3:Lerp(goal, alpha)
		return Color3.new(
			self.R + (goal.R - self.R) * alpha,
			self.G + (goal.G - self.G) * alpha,
			self.B + (goal.B - self.B) * alpha
		)
	end

	function Color3:ToHex()
		return string.format(
			"%02x%02x%02x",
			math.clamp(math.floor(self.R * 255 + 0.5), 0, 255),
			math.clamp(math.floor(self.G * 255 + 0.5), 0, 255),
			math.clamp(math.floor(self.B * 255 + 0.5), 0, 255)
		)
	end

	Color3MT.__index = Color3
	function Color3MT:__eq(other)
		return getmetatable(other) == Color3MT
			and self.R == other.R
			and self.G == other.G
			and self.B == other.B
	end
	function Color3MT:__tostring()
		return string.format("%g, %g, %g", self.R, self.G, self.B)
	end

	local UDimMT = { __rbxtype = "UDim" }
	local UDim = {}
	function UDim.new(scale, offset)
		return setmetatable({ Scale = scale or 0, Offset = offset or 0 }, UDimMT)
	end
	function UDimMT:__add(other)
		return UDim.new(self.Scale + other.Scale, self.Offset + other.Offset)
	end
	function UDimMT:__sub(other)
		return UDim.new(self.Scale - other.Scale, self.Offset - other.Offset)
	end
	function UDimMT:__eq(other)
		return getmetatable(other) == UDimMT
			and self.Scale == other.Scale
			and self.Offset == other.Offset
	end

	local UDim2MT = { __rbxtype = "UDim2" }
	local UDim2 = {}
	function UDim2.new(xs, xo, ys, yo)
		if getmetatable(xs) == UDimMT then
			return setmetatable({ X = xs, Y = xo or UDim.new(0, 0) }, UDim2MT)
		end
		return setmetatable({
			X = UDim.new(xs or 0, xo or 0),
			Y = UDim.new(ys or 0, yo or 0),
		}, UDim2MT)
	end
	function UDim2.fromScale(xs, ys)
		return UDim2.new(xs, 0, ys, 0)
	end
	function UDim2.fromOffset(xo, yo)
		return UDim2.new(0, xo, 0, yo)
	end
	function UDim2:Lerp(goal, alpha)
		return UDim2.new(
			self.X.Scale + (goal.X.Scale - self.X.Scale) * alpha,
			self.X.Offset + (goal.X.Offset - self.X.Offset) * alpha,
			self.Y.Scale + (goal.Y.Scale - self.Y.Scale) * alpha,
			self.Y.Offset + (goal.Y.Offset - self.Y.Offset) * alpha
		)
	end
	UDim2MT.__index = UDim2
	function UDim2MT:__eq(other)
		return getmetatable(other) == UDim2MT and self.X == other.X and self.Y == other.Y
	end

	local CFrameMT = { __rbxtype = "CFrame" }
	local CFrame = {}

	local function makeCFrame(x, y, z, r00, r01, r02, r10, r11, r12, r20, r21, r22)
		return setmetatable({
			X = x,
			Y = y,
			Z = z,
			_r = { r00, r01, r02, r10, r11, r12, r20, r21, r22 },
		}, CFrameMT)
	end

	function CFrame.new(a, b, c, ...)
		if a == nil then
			return makeCFrame(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
		end
		if getmetatable(a) == Vector3MT then
			if getmetatable(b) == Vector3MT then
				return CFrame.lookAt(a, b)
			end
			return makeCFrame(a.X, a.Y, a.Z, 1, 0, 0, 0, 1, 0, 0, 0, 1)
		end
		local rest = { ... }
		if #rest == 9 then
			return makeCFrame(a, b, c, table.unpack(rest))
		end
		return makeCFrame(a or 0, b or 0, c or 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
	end

	function CFrame.Angles(rx, ry, rz)
		local cx, sx = math.cos(rx or 0), math.sin(rx or 0)
		local cy, sy = math.cos(ry or 0), math.sin(ry or 0)
		local cz, sz = math.cos(rz or 0), math.sin(rz or 0)
		return makeCFrame(
			0, 0, 0,
			cy * cz, -cy * sz, sy,
			sx * sy * cz + cx * sz, -sx * sy * sz + cx * cz, -sx * cy,
			-cx * sy * cz + sx * sz, cx * sy * sz + sx * cz, cx * cy
		)
	end
	CFrame.fromEulerAnglesXYZ = CFrame.Angles

	function CFrame.fromEulerAnglesYXZ(rx, ry, rz)
		local cx, sx = math.cos(rx or 0), math.sin(rx or 0)
		local cy, sy = math.cos(ry or 0), math.sin(ry or 0)
		local cz, sz = math.cos(rz or 0), math.sin(rz or 0)
		return makeCFrame(
			0, 0, 0,
			cy * cz + sy * sx * sz, -cy * sz + sy * sx * cz, sy * cx,
			cx * sz, cx * cz, -sx,
			-sy * cz + cy * sx * sz, sy * sz + cy * sx * cz, cy * cx
		)
	end
	CFrame.fromOrientation = CFrame.fromEulerAnglesYXZ

	function CFrame.fromAxisAngle(axis, angle)
		local mag = axis.Magnitude
		if mag < 1e-12 or angle == 0 then
			return makeCFrame(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1)
		end
		local x, y, z = axis.X / mag, axis.Y / mag, axis.Z / mag
		local c = math.cos(angle)
		local s = math.sin(angle)
		local t = 1 - c
		return makeCFrame(
			0, 0, 0,
			t * x * x + c, t * x * y - z * s, t * x * z + y * s,
			t * x * y + z * s, t * y * y + c, t * y * z - x * s,
			t * x * z - y * s, t * y * z + x * s, t * z * z + c
		)
	end

	function CFrame.fromMatrix(pos, vX, vY, vZ)
		local zVec = vZ or vX:Cross(vY).Unit
		return makeCFrame(
			pos.X, pos.Y, pos.Z,
			vX.X, vY.X, zVec.X,
			vX.Y, vY.Y, zVec.Y,
			vX.Z, vY.Z, zVec.Z
		)
	end

	function CFrame.lookAt(at, target, up)
		local diff = target - at
		if diff.Magnitude < 1e-6 then
			return makeCFrame(at.X, at.Y, at.Z, 1, 0, 0, 0, 1, 0, 0, 0, 1)
		end
		local forward = diff.Unit
		local upVec = up or Vector3.new(0, 1, 0)
		local right = forward:Cross(upVec)
		if right.Magnitude < 1e-6 then
			right = forward:Cross(Vector3.new(0, 0, -1))
			if right.Magnitude < 1e-6 then
				right = Vector3.new(1, 0, 0)
			else
				right = right.Unit
			end
		else
			right = right.Unit
		end
		local trueUp = right:Cross(forward)
		return makeCFrame(
			at.X, at.Y, at.Z,
			right.X, trueUp.X, -forward.X,
			right.Y, trueUp.Y, -forward.Y,
			right.Z, trueUp.Z, -forward.Z
		)
	end

	function CFrame:GetComponents()
		local r = self._r
		return self.X, self.Y, self.Z, r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], r[9]
	end

	function CFrame:Inverse()
		local r = self._r
		local r00, r01, r02 = r[1], r[4], r[7]
		local r10, r11, r12 = r[2], r[5], r[8]
		local r20, r21, r22 = r[3], r[6], r[9]
		local nx = -(r00 * self.X + r01 * self.Y + r02 * self.Z)
		local ny = -(r10 * self.X + r11 * self.Y + r12 * self.Z)
		local nz = -(r20 * self.X + r21 * self.Y + r22 * self.Z)
		return makeCFrame(nx, ny, nz, r00, r01, r02, r10, r11, r12, r20, r21, r22)
	end

	function CFrame:ToAxisAngle()
		local r = self._r
		local trace = r[1] + r[5] + r[9]
		local cosTheta = math.clamp((trace - 1) * 0.5, -1, 1)
		local angle = math.acos(cosTheta)
		if angle < 1e-6 then
			return Vector3.new(1, 0, 0), 0
		end
		if math.abs(angle - math.pi) < 1e-5 then
			local xx = math.max(0, (r[1] + 1) * 0.5)
			local yy = math.max(0, (r[5] + 1) * 0.5)
			local zz = math.max(0, (r[9] + 1) * 0.5)
			local x, y, z
			if xx >= yy and xx >= zz then
				x = math.sqrt(xx)
				y = if x > 1e-6 then (r[2] + r[4]) / (4 * x) else 0
				z = if x > 1e-6 then (r[3] + r[7]) / (4 * x) else 0
			elseif yy >= xx and yy >= zz then
				y = math.sqrt(yy)
				x = if y > 1e-6 then (r[2] + r[4]) / (4 * y) else 0
				z = if y > 1e-6 then (r[6] + r[8]) / (4 * y) else 0
			else
				z = math.sqrt(zz)
				x = if z > 1e-6 then (r[3] + r[7]) / (4 * z) else 0
				y = if z > 1e-6 then (r[6] + r[8]) / (4 * z) else 0
			end
			local axis = Vector3.new(x, y, z)
			if axis.Magnitude < 1e-6 then
				return Vector3.new(1, 0, 0), math.pi
			end
			return axis.Unit, math.pi
		end
		local denom = 2 * math.sin(angle)
		local axis = Vector3.new(
			(r[8] - r[6]) / denom,
			(r[3] - r[7]) / denom,
			(r[4] - r[2]) / denom
		)
		return axis.Unit, angle
	end

	function CFrame:ToEulerAnglesXYZ()
		local r = self._r
		local rx = math.atan2(-r[6], r[9])
		local ry = math.asin(math.clamp(r[3], -1, 1))
		local rz = math.atan2(-r[2], r[1])
		return rx, ry, rz
	end

	function CFrame:ToOrientation()
		local r = self._r
		local rx = math.asin(math.clamp(-r[6], -1, 1))
		local ry = math.atan2(r[3], r[9])
		local rz = math.atan2(r[4], r[5])
		return rx, ry, rz
	end
	CFrame.ToEulerAnglesYXZ = CFrame.ToOrientation

	function CFrame:Lerp(goal, alpha)
		local pos = self.Position:Lerp(goal.Position, alpha)
		local deltaRot = self.Rotation:Inverse() * goal.Rotation
		local axis, angle = deltaRot:ToAxisAngle()
		local rot = self.Rotation * CFrame.fromAxisAngle(axis, angle * alpha)
		return makeCFrame(pos.X, pos.Y, pos.Z, table.unpack(rot._r))
	end

	function CFrame:ToWorldSpace(cf)
		return self * cf
	end

	function CFrame:ToObjectSpace(cf)
		return self:Inverse() * cf
	end

	function CFrame:PointToWorldSpace(v)
		return self * v
	end

	function CFrame:PointToObjectSpace(v)
		return self:Inverse() * v
	end

	function CFrame:VectorToWorldSpace(v)
		local r = self._r
		return Vector3.new(
			r[1] * v.X + r[2] * v.Y + r[3] * v.Z,
			r[4] * v.X + r[5] * v.Y + r[6] * v.Z,
			r[7] * v.X + r[8] * v.Y + r[9] * v.Z
		)
	end

	function CFrame:VectorToObjectSpace(v)
		local r = self._r
		return Vector3.new(
			r[1] * v.X + r[4] * v.Y + r[7] * v.Z,
			r[2] * v.X + r[5] * v.Y + r[8] * v.Z,
			r[3] * v.X + r[6] * v.Y + r[9] * v.Z
		)
	end

	function CFrameMT:__index(key)
		if key == "Position" or key == "p" then
			return Vector3.new(self.X, self.Y, self.Z)
		elseif key == "Rotation" then
			return makeCFrame(0, 0, 0, table.unpack(self._r))
		elseif key == "LookVector" then
			return Vector3.new(-self._r[3], -self._r[6], -self._r[9])
		elseif key == "RightVector" or key == "XVector" then
			return Vector3.new(self._r[1], self._r[4], self._r[7])
		elseif key == "UpVector" or key == "YVector" then
			return Vector3.new(self._r[2], self._r[5], self._r[8])
		elseif key == "ZVector" then
			return Vector3.new(self._r[3], self._r[6], self._r[9])
		end
		return CFrame[key]
	end

	function CFrameMT:__mul(other)
		local a = self._r
		if getmetatable(other) == Vector3MT then
			return Vector3.new(
				a[1] * other.X + a[2] * other.Y + a[3] * other.Z + self.X,
				a[4] * other.X + a[5] * other.Y + a[6] * other.Z + self.Y,
				a[7] * other.X + a[8] * other.Y + a[9] * other.Z + self.Z
			)
		end
		local b = other._r
		return makeCFrame(
			a[1] * other.X + a[2] * other.Y + a[3] * other.Z + self.X,
			a[4] * other.X + a[5] * other.Y + a[6] * other.Z + self.Y,
			a[7] * other.X + a[8] * other.Y + a[9] * other.Z + self.Z,
			a[1] * b[1] + a[2] * b[4] + a[3] * b[7],
			a[1] * b[2] + a[2] * b[5] + a[3] * b[8],
			a[1] * b[3] + a[2] * b[6] + a[3] * b[9],
			a[4] * b[1] + a[5] * b[4] + a[6] * b[7],
			a[4] * b[2] + a[5] * b[5] + a[6] * b[8],
			a[4] * b[3] + a[5] * b[6] + a[6] * b[9],
			a[7] * b[1] + a[8] * b[4] + a[9] * b[7],
			a[7] * b[2] + a[8] * b[5] + a[9] * b[8],
			a[7] * b[3] + a[8] * b[6] + a[9] * b[9]
		)
	end

	function CFrameMT:__add(vec)
		return makeCFrame(self.X + vec.X, self.Y + vec.Y, self.Z + vec.Z, table.unpack(self._r))
	end

	function CFrameMT:__sub(vec)
		return makeCFrame(self.X - vec.X, self.Y - vec.Y, self.Z - vec.Z, table.unpack(self._r))
	end

	function CFrame:FuzzyEq(other, eps)
		if getmetatable(other) ~= CFrameMT then
			return false
		end
		local e = eps or 1e-5
		if math.abs(self.X - other.X) > e or math.abs(self.Y - other.Y) > e or math.abs(self.Z - other.Z) > e then
			return false
		end
		for i = 1, 9 do
			if math.abs(self._r[i] - other._r[i]) > e then
				return false
			end
		end
		return true
	end

	function CFrameMT:__eq(other)
		if getmetatable(other) ~= CFrameMT then
			return false
		end
		if self.X ~= other.X or self.Y ~= other.Y or self.Z ~= other.Z then
			return false
		end
		for i = 1, 9 do
			if self._r[i] ~= other._r[i] then
				return false
			end
		end
		return true
	end

	CFrame.identity = CFrame.new()

	local NumberRange = {}
	local NumberRangeMT = { __rbxtype = "NumberRange" }
	function NumberRange.new(minVal, maxVal)
		return setmetatable({ Min = minVal, Max = maxVal or minVal }, NumberRangeMT)
	end

	local Rect = {}
	local RectMT = { __rbxtype = "Rect" }
	function Rect.new(minX, minY, maxX, maxY)
		if getmetatable(minX) == Vector2MT then
			return setmetatable({
				Min = minX,
				Max = minY,
				Width = minY.X - minX.X,
				Height = minY.Y - minX.Y,
			}, RectMT)
		end
		local mn = Vector2.new(minX or 0, minY or 0)
		local mx = Vector2.new(maxX or 0, maxY or 0)
		return setmetatable({
			Min = mn,
			Max = mx,
			Width = mx.X - mn.X,
			Height = mx.Y - mn.Y,
		}, RectMT)
	end

	local TweenInfo = {}
	local TweenInfoMT = { __rbxtype = "TweenInfo" }
	function TweenInfo.new(time, easingStyle, easingDirection, repeatCount, reverses, delayTime)
		return setmetatable({
			Time = time or 1,
			EasingStyle = easingStyle,
			EasingDirection = easingDirection,
			RepeatCount = repeatCount or 0,
			Reverses = reverses or false,
			DelayTime = delayTime or 0,
		}, TweenInfoMT)
	end

	local enumCache = {}
	local EnumItemMT = {
		__rbxtype = "EnumItem",
		__eq = function(a, b)
			return type(a) == "table"
				and type(b) == "table"
				and a._enumName == b._enumName
				and a.Name == b.Name
		end,
		__tostring = function(self)
			return "Enum." .. self._enumName .. "." .. self.Name
		end,
	}

	local SEEDED_ENUMS = {
		DeveloperMemoryTag = {
			"Internal", "HttpCache", "Instances", "Signals", "LuaHeap", "Script",
			"PhysicsCollision", "BaseParts", "GraphicsSolidModels", "GraphicsMeshParts",
			"GraphicsParticles", "GraphicsParts", "GraphicsSpatialHash", "GraphicsTerrain",
			"GraphicsTexture", "GraphicsTextureCharacter", "Sounds", "StreamingSounds",
			"TerrainVoxels", "Gui", "Animation", "Navigation", "GeometryCSG",
			"GraphicsMeshPartParts", "Place", "CoreMemory", "UntrackedMemory", "Default",
		},
		TeleportResult = {
			"Success", "Failure", "GameNotFound", "GameEnded", "GameFull",
			"Unauthorized", "Flooded", "IsTeleporting",
		},
		Platform = {
			"Windows", "OSX", "IOS", "Android", "XBoxOne", "PS4", "PS3", "XBox360",
			"WiiU", "NX", "Ouya", "AndroidTV", "Chromecast", "Linux", "SteamOS",
			"WebOS", "DOS", "BeOS", "UWP", "PS5", "MetaOS", "None",
		},
		MessageType = {
			"MessageOutput", "MessageInfo", "MessageWarning", "MessageError",
		},
		KeyCode = {
			"Unknown", "Backspace", "Tab", "Clear", "Return", "Pause", "Escape", "Space",
			"QuotedDouble", "Hash", "Dollar", "Percent", "Ampersand", "Quote",
			"LeftParenthesis", "RightParenthesis", "Asterisk", "Plus", "Comma", "Minus",
			"Period", "Slash", "Zero", "One", "Two", "Three", "Four", "Five", "Six",
			"Seven", "Eight", "Nine", "Colon", "Semicolon", "LessThan", "Equals",
			"GreaterThan", "Question", "At", "LeftBracket", "BackSlash", "RightBracket",
			"Caret", "Underscore", "Backquote",
			"A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
			"N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
			"LeftCurly", "Pipe", "RightCurly", "Tilde", "Delete",
			"KeypadZero", "KeypadOne", "KeypadTwo", "KeypadThree", "KeypadFour",
			"KeypadFive", "KeypadSix", "KeypadSeven", "KeypadEight", "KeypadNine",
			"KeypadPeriod", "KeypadDivide", "KeypadMultiply", "KeypadMinus",
			"KeypadPlus", "KeypadEnter", "KeypadEquals",
			"Up", "Down", "Right", "Left", "Insert", "Home", "End", "PageUp", "PageDown",
			"F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
			"F13", "F14", "F15",
			"NumLock", "CapsLock", "ScrollLock", "RightShift", "LeftShift",
			"RightControl", "LeftControl", "RightAlt", "LeftAlt", "RightMeta", "LeftMeta",
			"LeftSuper", "RightSuper", "Mode", "Compose", "Help", "Print", "SysReq",
			"Break", "Menu", "Power", "Euro", "Undo",
			"ButtonX", "ButtonY", "ButtonA", "ButtonB", "ButtonR1", "ButtonL1",
			"ButtonR2", "ButtonL2", "ButtonR3", "ButtonL3", "ButtonStart", "ButtonSelect",
			"DPadLeft", "DPadRight", "DPadUp", "DPadDown", "Thumbstick1", "Thumbstick2",
		},
	}

	local function getEnumType(enumName)
		local existing = enumCache[enumName]
		if existing then
			return existing
		end
		local items = {}
		local byValue = {}
		local nextValue = 0
		local isStrict = SEEDED_ENUMS[enumName] ~= nil

		local enumObj
		local function registerItem(itemName)
			local item = items[itemName]
			if not item then
				nextValue += 1
				item = setmetatable({
					Name = itemName,
					Value = nextValue,
					EnumType = enumObj,
					_enumName = enumName,
				}, EnumItemMT)
				items[itemName] = item
				byValue[nextValue] = item
			end
			return item
		end

		enumObj = setmetatable({}, {
			__rbxtype = "Enum",
			__tostring = function()
				return "Enum." .. enumName
			end,
			__index = function(self, itemName)
				if itemName == "GetEnumItems" then
					return function()
						local list = {}
						for _, item in pairs(items) do
							table.insert(list, item)
						end
						table.sort(list, function(a, b)
							return a.Value < b.Value
						end)
						return list
					end
				elseif itemName == "FromName" then
					return function(_, name)
						if type(name) ~= "string" or #name == 0 then
							return nil
						end
						if isStrict then
							return items[name]
						end
						if string.match(name, "^[%a_][%w_]*$") == nil then
							return nil
						end
						return registerItem(name)
					end
				elseif itemName == "FromValue" then
					return function(_, val)
						return byValue[val]
					end
				end
				return registerItem(itemName)
			end,
		})

		if isStrict then
			for _, memberName in ipairs(SEEDED_ENUMS[enumName]) do
				registerItem(memberName)
			end
		end

		enumCache[enumName] = enumObj
		return enumObj
	end

	local Enum = setmetatable({}, {
		__rbxtype = "Enums",
		__index = function(_, enumName)
			return getEnumType(enumName)
		end,
	})

	function DataTypes.deserialize(value)
		if type(value) ~= "table" then
			return value
		end
		local tag = value.__type
		if tag == "Vector3" then
			return Vector3.new(value.x, value.y, value.z)
		elseif tag == "Vector2" then
			return Vector2.new(value.x, value.y)
		elseif tag == "Color3" then
			return Color3.new(value.r, value.g, value.b)
		end
		return value
	end

	local BrickColorMT = { __rbxtype = "BrickColor" }
	local BRICK_PALETTE = {
		White = Color3.fromRGB(242, 243, 243),
		Black = Color3.fromRGB(27, 42, 53),
		["Bright red"] = Color3.fromRGB(196, 40, 28),
		["Bright blue"] = Color3.fromRGB(13, 105, 172),
		["Bright green"] = Color3.fromRGB(75, 151, 75),
		["Bright yellow"] = Color3.fromRGB(245, 205, 48),
		["Medium stone grey"] = Color3.fromRGB(163, 162, 165),
	}
	local BrickColor = {}
	function BrickColor.new(val, g, b)
		if type(val) == "string" then
			local col = BRICK_PALETTE[val] or BRICK_PALETTE["Medium stone grey"]
			return setmetatable({ Name = val, Color = col, Number = 194 }, BrickColorMT)
		elseif type(val) == "number" and g ~= nil and b ~= nil then
			return setmetatable({ Name = "Custom", Color = Color3.new(val, g, b), Number = 194 }, BrickColorMT)
		elseif getmetatable(val) == Color3MT then
			return setmetatable({ Name = "Custom", Color = val, Number = 194 }, BrickColorMT)
		end
		return setmetatable({ Name = "Medium stone grey", Color = BRICK_PALETTE["Medium stone grey"], Number = 194 }, BrickColorMT)
	end
	function BrickColor.White()
		return BrickColor.new("White")
	end
	function BrickColor.Black()
		return BrickColor.new("Black")
	end
	function BrickColor.Red()
		return BrickColor.new("Bright red")
	end
	function BrickColor.Blue()
		return BrickColor.new("Bright blue")
	end
	function BrickColor.Green()
		return BrickColor.new("Bright green")
	end
	function BrickColor.Yellow()
		return BrickColor.new("Bright yellow")
	end
	function BrickColor.Random()
		return BrickColor.new("Bright blue")
	end
	function BrickColorMT:__eq(other)
		return getmetatable(other) == BrickColorMT and self.Name == other.Name
	end
	function BrickColorMT:__tostring()
		return self.Name
	end

	local NumberSequenceKeypoint = {}
	local NumberSequenceKeypointMT = { __rbxtype = "NumberSequenceKeypoint" }
	function NumberSequenceKeypoint.new(t, value, envelope)
		return setmetatable({ Time = t, Value = value, Envelope = envelope or 0 }, NumberSequenceKeypointMT)
	end

	local NumberSequence = {}
	local NumberSequenceMT = { __rbxtype = "NumberSequence" }
	function NumberSequence.new(a, b)
		if type(a) == "table" then
			return setmetatable({ Keypoints = table.clone(a) }, NumberSequenceMT)
		end
		local v1 = a or 0
		local v2 = if b ~= nil then b else v1
		return setmetatable({
			Keypoints = {
				NumberSequenceKeypoint.new(0, v1, 0),
				NumberSequenceKeypoint.new(1, v2, 0),
			},
		}, NumberSequenceMT)
	end

	local ColorSequenceKeypoint = {}
	local ColorSequenceKeypointMT = { __rbxtype = "ColorSequenceKeypoint" }
	function ColorSequenceKeypoint.new(t, color)
		return setmetatable({ Time = t, Value = color }, ColorSequenceKeypointMT)
	end

	local ColorSequence = {}
	local ColorSequenceMT = { __rbxtype = "ColorSequence" }
	function ColorSequence.new(a, b)
		if type(a) == "table" and getmetatable(a) ~= Color3MT then
			return setmetatable({ Keypoints = table.clone(a) }, ColorSequenceMT)
		end
		local c1 = a or Color3.new(1, 1, 1)
		local c2 = if b ~= nil then b else c1
		return setmetatable({
			Keypoints = {
				ColorSequenceKeypoint.new(0, c1),
				ColorSequenceKeypoint.new(1, c2),
			},
		}, ColorSequenceMT)
	end

	local Ray = {}
	local RayMT = { __rbxtype = "Ray" }
	function Ray.new(origin, direction)
		return setmetatable({
			Origin = origin or Vector3.zero,
			Direction = direction or Vector3.zero,
			Unit = { Origin = origin or Vector3.zero, Direction = (direction or Vector3.zero).Unit },
		}, RayMT)
	end

	local RaycastParams = {}
	local RaycastParamsMT = { __rbxtype = "RaycastParams" }
	function RaycastParams.new()
		return setmetatable({
			FilterDescendantsInstances = {},
			FilterType = Enum.RaycastFilterType.Exclude,
			IgnoreWater = false,
			CollisionGroup = "Default",
			RespectCanCollide = false,
			BruteForceAllSlow = false,
		}, RaycastParamsMT)
	end

	local OverlapParams = {}
	local OverlapParamsMT = { __rbxtype = "OverlapParams" }
	function OverlapParams.new()
		return setmetatable({
			FilterDescendantsInstances = {},
			FilterType = Enum.RaycastFilterType.Exclude,
			MaxParts = 0,
			CollisionGroup = "Default",
			RespectCanCollide = false,
		}, OverlapParamsMT)
	end

	local Region3 = {}
	local Region3MT = { __rbxtype = "Region3" }
	function Region3.new(minVec, maxVec)
		local size = maxVec - minVec
		local center = (minVec + maxVec) * 0.5
		return setmetatable({
			CFrame = CFrame.new(center),
			Size = size,
		}, Region3MT)
	end

	local RandomMT = { __rbxtype = "Random" }
	local RandomMethods = {}
	local autoSeedCounter = 0x12345678

	local function stepRng(state)
		local x = state._s
		x = bit32.bxor(x, bit32.lshift(x, 13))
		x = bit32.bxor(x, bit32.rshift(x, 17))
		x = bit32.bxor(x, bit32.lshift(x, 5))
		if x == 0 then
			x = 0x9E3779B9
		end
		state._s = x
		return x
	end

	function RandomMethods:NextNumber(minVal, maxVal)
		local u = stepRng(self) / 4294967296
		if minVal == nil then
			return u
		end
		local hi = if maxVal ~= nil then maxVal else 1
		return minVal + u * (hi - minVal)
	end

	function RandomMethods:NextInteger(minVal, maxVal)
		assert(type(minVal) == "number" and type(maxVal) == "number", "Random:NextInteger expects two numbers")
		local lo = math.min(math.floor(minVal), math.floor(maxVal))
		local hi = math.max(math.floor(minVal), math.floor(maxVal))
		local span = hi - lo + 1
		return lo + (stepRng(self) % span)
	end

	function RandomMethods:NextUnitVector()
		local z = self:NextNumber(-1, 1)
		local theta = self:NextNumber(0, math.pi * 2)
		local r = math.sqrt(math.max(0, 1 - z * z))
		return Vector3.new(r * math.cos(theta), r * math.sin(theta), z)
	end

	function RandomMethods:Shuffle(tbl)
		for i = #tbl, 2, -1 do
			local j = self:NextInteger(1, i)
			tbl[i], tbl[j] = tbl[j], tbl[i]
		end
	end

	function RandomMethods:Clone()
		return setmetatable({ _s = self._s }, RandomMT)
	end

	RandomMT.__index = RandomMethods

	local Random = {}
	function Random.new(seed)
		local s
		if seed ~= nil then
			s = bit32.band(math.floor(math.abs(seed)), 0xFFFFFFFF)
		else
			autoSeedCounter = bit32.band(autoSeedCounter + 0x9E3779B9, 0xFFFFFFFF)
			s = autoSeedCounter
		end
		if s == 0 then
			s = 0x6D2B79F5
		end
		return setmetatable({ _s = s }, RandomMT)
	end

	local BASE_EPOCH = 1700000000
	local DateTimeMT = { __rbxtype = "DateTime" }
	local DateTimeMethods = {}
	local DateTime = {}

	local function makeDateTime(millis)
		local ms = math.floor(millis)
		return setmetatable({
			UnixTimestampMillis = ms,
			UnixTimestamp = math.floor(ms / 1000),
		}, DateTimeMT)
	end

	function DateTime.now()
		local nowSec = if scheduler then (BASE_EPOCH + scheduler.now()) else BASE_EPOCH
		return makeDateTime(nowSec * 1000)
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
		if mo < 1 or mo > 12 or d < 1 or h > 23 or mi > 59 or s > 59 then
			return false
		end
		local isLeap = y % 4 == 0 and (y % 100 ~= 0 or y % 400 == 0)
		local daysInMonth = { 31, if isLeap then 29 else 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31 }
		return d <= daysInMonth[mo]
	end

	function DateTime.fromIsoDate(iso)
		local y, mo, d, h, mi, s = string.match(iso, "(%d+)%-(%d+)%-(%d+)T(%d+):(%d+):(%d+)")
		if
			not y
			or not isValidDate(tonumber(y), tonumber(mo), tonumber(d), tonumber(h), tonumber(mi), tonumber(s))
		then
			return nil
		end
		local t = unixFromCivil(tonumber(y), tonumber(mo), tonumber(d), tonumber(h), tonumber(mi), tonumber(s))
		return makeDateTime(t * 1000)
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

	function DateTimeMethods:ToLocalTime()
		return self:ToUniversalTime()
	end

	DateTimeMT.__index = DateTimeMethods
	function DateTimeMT:__eq(other)
		return getmetatable(other) == DateTimeMT and self.UnixTimestampMillis == other.UnixTimestampMillis
	end

	local Path2DControlPoint = {}
	local Path2DControlPointMT = { __rbxtype = "Path2DControlPoint" }
	function Path2DControlPoint.new(position, leftTangent, rightTangent)
		return setmetatable({
			Position = position or UDim2.new(),
			LeftTangent = leftTangent or UDim2.new(),
			RightTangent = rightTangent or UDim2.new(),
		}, Path2DControlPointMT)
	end

	local Font = {}
	local FontMT = { __rbxtype = "Font" }
	function Font.new(family, weight, style)
		return setmetatable({
			Family = family or "rbxasset://fonts/families/SourceSansPro.json",
			Weight = weight or Enum.FontWeight.Regular,
			Style = style or Enum.FontStyle.Normal,
			Bold = false,
		}, FontMT)
	end
	function Font.fromEnum(fontEnum)
		return Font.new("rbxasset://fonts/families/" .. tostring(fontEnum.Name) .. ".json")
	end
	function Font.fromName(name, weight, style)
		return Font.new("rbxasset://fonts/families/" .. tostring(name) .. ".json", weight, style)
	end
	function Font.fromId(id, weight, style)
		return Font.new("rbxassetid://" .. tostring(id), weight, style)
	end

	local PhysicalProperties = {}
	local PhysicalPropertiesMT = { __rbxtype = "PhysicalProperties" }
	function PhysicalProperties.new(density, friction, elasticity, frictionWeight, elasticityWeight)
		return setmetatable({
			Density = density or 0.7,
			Friction = friction or 0.3,
			Elasticity = elasticity or 0.5,
			FrictionWeight = frictionWeight or 1,
			ElasticityWeight = elasticityWeight or 1,
		}, PhysicalPropertiesMT)
	end

	local Faces = {}
	local FacesMT = { __rbxtype = "Faces" }
	function Faces.new(...)
		local f = { Top = false, Bottom = false, Left = false, Right = false, Back = false, Front = false }
		for _, face in ipairs({ ... }) do
			if type(face) == "table" and face.Name and f[face.Name] ~= nil then
				f[face.Name] = true
			end
		end
		return setmetatable(f, FacesMT)
	end

	local Axes = {}
	local AxesMT = { __rbxtype = "Axes" }
	function Axes.new(...)
		local a = { X = false, Y = false, Z = false, Top = false, Bottom = false, Left = false, Right = false, Back = false, Front = false }
		for _, axis in ipairs({ ... }) do
			if type(axis) == "table" and axis.Name and a[axis.Name] ~= nil then
				a[axis.Name] = true
			end
		end
		return setmetatable(a, AxesMT)
	end

	local PathWaypoint = {}
	local PathWaypointMT = { __rbxtype = "PathWaypoint" }
	function PathWaypoint.new(position, action, label)
		return setmetatable({
			Position = position or Vector3.zero,
			Action = action or Enum.PathWaypointAction.Walk,
			Label = label or "",
		}, PathWaypointMT)
	end

	local FloatCurveKey = {}
	local FloatCurveKeyMT = { __rbxtype = "FloatCurveKey" }
	function FloatCurveKey.new(time, value, interpolation)
		return setmetatable({
			Time = time or 0,
			Value = value or 0,
			Interpolation = interpolation or Enum.KeyInterpolationMode.Cubic,
			LeftTangent = 0,
			RightTangent = 0,
		}, FloatCurveKeyMT)
	end

	local RotationCurveKey = {}
	local RotationCurveKeyMT = { __rbxtype = "RotationCurveKey" }
	function RotationCurveKey.new(time, value, interpolation)
		return setmetatable({
			Time = time or 0,
			Value = value or CFrame.identity,
			Interpolation = interpolation or Enum.KeyInterpolationMode.Cubic,
		}, RotationCurveKeyMT)
	end

	local GetTextBoundsParams = {}
	function GetTextBoundsParams.new()
		return { Text = "", Font = Font.new(), Size = 14, Width = 0, RichText = false }
	end

	local DataStoreOptions = {}
	function DataStoreOptions.new()
		return { AllScopes = false, SetExperimentalFeatures = function() end }
	end

	local DataStoreSetOptions = {}
	function DataStoreSetOptions.new()
		return { SetMetadata = function() end, GetMetadata = function() return {} end }
	end

	local DataStoreIncrementOptions = {}
	function DataStoreIncrementOptions.new()
		return { SetMetadata = function() end, GetMetadata = function() return {} end }
	end

	local TeleportOptions = {}
	function TeleportOptions.new()
		local data = nil
		return {
			ShouldReserveServer = false,
			ReservedServerAccessCode = "",
			ServerInstanceId = "",
			SetTeleportData = function(_, d) data = d end,
			GetTeleportData = function() return data end,
		}
	end

	local CatalogSearchParams = {}
	function CatalogSearchParams.new()
		return { SearchKeyword = "", MinPrice = 0, MaxPrice = 0, SortType = Enum.CatalogSortType.Relevance }
	end

	local SecurityCapabilities = {}
	local SecurityCapabilitiesMT = { __rbxtype = "SecurityCapabilities" }
	local SecurityCapabilitiesMethods = {}
	function SecurityCapabilitiesMethods:Contains()
		return true
	end
	SecurityCapabilitiesMT.__index = SecurityCapabilitiesMethods
	function SecurityCapabilities.new()
		return setmetatable({}, SecurityCapabilitiesMT)
	end
	function SecurityCapabilities.fromCurrent()
		return setmetatable({}, SecurityCapabilitiesMT)
	end

	DataTypes.Vector3 = Vector3
	DataTypes.Vector2 = Vector2
	DataTypes.CFrame = CFrame
	DataTypes.Color3 = Color3
	DataTypes.UDim = UDim
	DataTypes.UDim2 = UDim2
	DataTypes.NumberRange = NumberRange
	DataTypes.Rect = Rect
	DataTypes.TweenInfo = TweenInfo
	DataTypes.Enum = Enum
	DataTypes.BrickColor = BrickColor
	DataTypes.NumberSequence = NumberSequence
	DataTypes.NumberSequenceKeypoint = NumberSequenceKeypoint
	DataTypes.ColorSequence = ColorSequence
	DataTypes.ColorSequenceKeypoint = ColorSequenceKeypoint
	DataTypes.Ray = Ray
	DataTypes.RaycastParams = RaycastParams
	DataTypes.OverlapParams = OverlapParams
	DataTypes.Region3 = Region3
	DataTypes.Random = Random
	DataTypes.DateTime = DateTime
	DataTypes.Path2DControlPoint = Path2DControlPoint
	DataTypes.Font = Font
	DataTypes.PhysicalProperties = PhysicalProperties
	DataTypes.Faces = Faces
	DataTypes.Axes = Axes
	DataTypes.PathWaypoint = PathWaypoint
	DataTypes.FloatCurveKey = FloatCurveKey
	DataTypes.RotationCurveKey = RotationCurveKey
	DataTypes.GetTextBoundsParams = GetTextBoundsParams
	DataTypes.DataStoreOptions = DataStoreOptions
	DataTypes.DataStoreSetOptions = DataStoreSetOptions
	DataTypes.DataStoreIncrementOptions = DataStoreIncrementOptions
	DataTypes.TeleportOptions = TeleportOptions
	DataTypes.CatalogSearchParams = CatalogSearchParams
	DataTypes.SecurityCapabilities = SecurityCapabilities

	return DataTypes
end
