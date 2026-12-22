-- TestEZ gives the test words to the callbacks of `describe` and `it`, wherever they were written.
return function()
	it("sees the test words", function()
		expect(1).to.equal(1)
	end)
end
