-- The selectors of `Instance:QueryDescendants`, such as `Model.Red > Part#Handle[Anchored = true]`.
--
-- parse(selector) gives a list of chains. A chain is a list of steps, and every step has a link to
-- the one before it (">" for a parent, ">>" for any ancestor) and the checks for one instance.
return function()
	local function invalid(selector, position)
		local rest = string.sub(selector, position)
		error(
			string.format(
				"QueryDescendants: cannot read the selector %q at %s",
				selector,
				if rest == "" then "its end" else string.format("%q", rest)
			),
			0
		)
	end

	local function stateOf(inst)
		return rawget(inst, "_state")
	end

	local function positionOf(inst)
		if inst:IsA("PVInstance") then
			return inst:GetPivot().Position
		elseif inst:IsA("Attachment") then
			return inst.WorldPosition
		end
		return nil
	end

	local function isValue(value, text, isQuoted)
		local kind = type(value)
		if kind == "string" then
			return value == text
		elseif isQuoted then
			return false
		elseif kind == "number" then
			return value == tonumber(text)
		end
		return kind == "boolean" and tostring(value) == text
	end

	local matchesAny

	local function matchesStep(step, inst, root)
		for _, check in step.checks do
			if not check(inst, root) then
				return false
			end
		end
		return true
	end

	local function matchesChain(chain, last, inst, root)
		local step = chain[last]
		if not matchesStep(step, inst, root) then
			return false
		end
		local parent = stateOf(inst).parent
		if last == 1 then
			return step.link == ">>" or parent == root
		end
		while parent ~= nil and parent ~= root do
			if matchesChain(chain, last - 1, parent, root) then
				return true
			elseif step.link == ">" then
				return false
			end
			parent = stateOf(parent).parent
		end
		return false
	end

	function matchesAny(chains, inst, root)
		for _, chain in chains do
			if matchesChain(chain, #chain, inst, root) then
				return true
			end
		end
		return false
	end

	local function select(chains, root)
		local found = {}
		for _, inst in root:GetDescendants() do
			if matchesAny(chains, inst, root) then
				table.insert(found, inst)
			end
		end
		return found
	end

	local function parse(selector)
		local position = 1

		local function take(pattern)
			local first, last, captured = string.find(selector, "^%s*" .. pattern, position)
			if first == nil then
				return nil
			end
			position = last + 1
			return captured or true
		end
		-- Without spaces before it, because a space ends a step.
		local function takeHere(pattern)
			local first, last, captured = string.find(selector, "^" .. pattern, position)
			if first == nil then
				return nil
			end
			position = last + 1
			return captured or true
		end
		local function need(value)
			return if value == nil then invalid(selector, position) else value
		end

		local parseList

		local PSEUDO_CLASSES = {
			["not"] = function()
				local chains = parseList()
				return function(inst, root)
					return not matchesAny(chains, inst, root)
				end
			end,
			has = function()
				local chains = parseList()
				return function(inst)
					return #select(chains, inst) > 0
				end
			end,
			["in-radius"] = function()
				local studs = need(tonumber(need(take("([%d%.]+)"))))
				need(take(","))
				local chains = parseList()
				return function(inst, root)
					local position = positionOf(inst)
					if position == nil then
						return false
					end
					for _, other in select(chains, root) do
						local otherPosition = positionOf(other)
						if otherPosition ~= nil and (otherPosition - position).Magnitude <= studs then
							return true
						end
					end
					return false
				end
			end,
		}

		local function parseBrackets()
			local isAttribute = take("%$") ~= nil
			local name = need(take("([%w_%-%./]+)"))
			local text, isQuoted = nil, false
			if take("=") then
				text = take('"([^"]*)"') or take("'([^']*)'")
				isQuoted = text ~= nil
				text = text or need(take("([%w_%-%.]+)"))
			elseif not isAttribute then
				invalid(selector, position)
			end
			need(take("%]"))
			if isAttribute then
				return function(inst)
					local value = inst:GetAttribute(name)
					return value ~= nil and (text == nil or isValue(value, text, isQuoted))
				end
			end
			return function(inst)
				local ok, value = pcall(function()
					return inst[name]
				end)
				return ok and isValue(value, text, isQuoted)
			end
		end

		local function parseStep(link)
			local checks = {}
			local className = take("([%a_][%w_]*)")
			if className then
				table.insert(checks, function(inst)
					return inst:IsA(className)
				end)
			else
				take("")
			end
			while true do
				if takeHere("%.") then
					local tag = need(takeHere("([%w_%-]+)"))
					table.insert(checks, function(inst)
						return inst:HasTag(tag)
					end)
				elseif takeHere("#") then
					local name = need(takeHere("([%w_%-]+)"))
					table.insert(checks, function(inst)
						return stateOf(inst).name == name
					end)
				elseif takeHere("%[") then
					table.insert(checks, parseBrackets())
				elseif takeHere(":") then
					local start = position
					local parsePseudoClass = PSEUDO_CLASSES[need(takeHere("([%a%-]+)"))]
					if parsePseudoClass == nil or not takeHere("%(") then
						invalid(selector, start)
					end
					table.insert(checks, parsePseudoClass())
					need(take("%)"))
				else
					break
				end
			end
			if #checks == 0 then
				invalid(selector, position)
			end
			return { link = link, checks = checks }
		end

		local function takeLink()
			return if take(">>") then ">>" elseif take(">") then ">" else nil
		end

		function parseList()
			local chains = {}
			repeat
				local chain = { parseStep(takeLink() or ">>") }
				local link = takeLink()
				while link do
					table.insert(chain, parseStep(link))
					link = takeLink()
				end
				table.insert(chains, chain)
			until not take(",")
			return chains
		end

		local chains = parseList()
		take("")
		if position <= #selector then
			invalid(selector, position)
		end
		return chains
	end

	return function(root, selector)
		return select(parse(selector), root)
	end
end
