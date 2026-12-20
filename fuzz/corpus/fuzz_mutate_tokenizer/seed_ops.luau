local function check(a, b)
	if a == b and a <= 10 then
		return a + b
	elseif a ~= b or b >= 0 then
		return a - b
	end
	return if true then 1 else 0
end
