-- Words and habits of other test libraries: TestEZ chains, helper modules, tests that wait.
return function()
	describe("a helper module", require("./helpers/cases"))

	describe("chains", function()
		it("take the words in any order", function()
			expect(1).to.be.ok()
			expect(1).to.be.a("number")
			expect("x").to.never.equal("y")
			expect("x").never.to.equal("y")
			expect(1).to.be.near(1.05, 0.1)
			expect(1).to.never.be.near(1.05, 0.01)
			expect(function()
				error("boom")
			end).to.throw("boom")
			expect(1).equal(1)
		end)

		it("take matchers from expect.extend", function()
			expect.extend({
				even = function(value)
					return { pass = value % 2 == 0, message = "not even" }
				end,
			})
			expect(2).to.be.even()
			expect(3).never.to.be.even()
		end)
	end)

	describe("time", function()
		it("lets a test wait", function()
			local started = os.clock()
			task.wait(2)
			expect(os.clock() - started).to.be.near(2, 0.01)
		end)

		it("never shows the same clock twice", function()
			expect(os.clock() < os.clock()).to.equal(true)
		end)

		it("runs the old spawn a frame later", function()
			local ran = false
			spawn(function()
				ran = true
			end)
			expect(ran).to.equal(false)
			task.wait(0.1)
			expect(ran).to.equal(true)
		end)

		it("keeps an error in a thread away from its caller", function()
			local reached = false
			expect(function()
				task.spawn(error, "inner")
				reached = true
			end).to.throw("inner")
			expect(reached).to.equal(true)
		end)
	end)

	it("treats a mock as a function", function()
		local spy = mock.fn()
		expect(type(spy)).to.equal("function")
		expect(typeof(spy)).to.equal("function")
	end)

	it("has the old globals", function()
		expect(Game).to.equal(game)
		expect(Workspace).to.equal(workspace)
		expect(settings().Rendering).to.be.ok()
		expect(UserSettings():GetService("UserGameSettings")).to.be.ok()
		expect(typeof(version())).to.equal("string")
	end)
end
