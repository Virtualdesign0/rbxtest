-- The words of TestEZ, such as `expect(x).to.be.ok()`.
export type ExpectChain = {
	to: ExpectChain,
	be: ExpectChain,
	been: ExpectChain,
	have: ExpectChain,
	was: ExpectChain,
	at: ExpectChain,
	never: ExpectChain,
	ok: () -> ExpectChain,
	a: (expectedType: string) -> ExpectChain,
	an: (expectedType: string) -> ExpectChain,
	equal: (expected: any) -> ExpectChain,
	near: (expected: number, limit: number?) -> ExpectChain,
	throw: (expectedSubstr: string?) -> ExpectChain,
}

export type ExpectMatchers = {
	toBe: (expected: any) -> (),
	toEqual: (expected: any) -> (),
	toStrictEqual: (expected: any) -> (),
	toMatchObject: (expected: any) -> (),
	toHaveProperty: (path: any, value: any?) -> (),
	toMatchSnapshot: (hint: string?) -> (),
	toBeNil: () -> (),
	toBeDefined: () -> (),
	toBeTruthy: () -> (),
	toBeFalsy: () -> (),
	toBeTypeOf: (expectedType: string) -> (),
	toBeInstanceOf: (class: any) -> (),
	toBeNaN: () -> (),
	toBeGreaterThan: (n: number) -> (),
	toBeGreaterThanOrEqual: (n: number) -> (),
	toBeLessThan: (n: number) -> (),
	toBeLessThanOrEqual: (n: number) -> (),
	toBeCloseTo: (expected: number, precision: number?) -> (),
	toContain: (item: any) -> (),
	toContainEqual: (item: any) -> (),
	toMatch: (pattern: string) -> (),
	toHaveLength: (expectedLen: number) -> (),
	toThrow: (expectedSubstr: string?) -> (),
	toHaveBeenCalled: () -> (),
	toHaveBeenCalledTimes: (expectedCount: number) -> (),
	toHaveBeenCalledWith: (...any) -> (),
	toHaveBeenNthCalledWith: (index: number, ...any) -> (),
	toHaveBeenLastCalledWith: (...any) -> (),
	toHaveReturned: () -> (),
	toHaveReturnedTimes: (count: number) -> (),
	toHaveReturnedWith: (value: any) -> (),
	toHaveNthReturnedWith: (index: number, value: any) -> (),
	toHaveLastReturnedWith: (value: any) -> (),
	never: ExpectMatchers,
	to: ExpectChain,
	be: ExpectChain,
	equal: (expected: any) -> ExpectChain,
	throw: (expectedSubstr: string?) -> ExpectChain,
}

export type MockSpy = {
	calls: { { [number]: any, n: number } },
	results: { any },
	mockReturnValue: (self: MockSpy, value: any) -> MockSpy,
	mockReturnValueOnce: (self: MockSpy, value: any) -> MockSpy,
	mockReturnThis: (self: MockSpy) -> MockSpy,
	mockImplementation: (self: MockSpy, fn: (...any) -> ...any) -> MockSpy,
	mockImplementationOnce: (self: MockSpy, fn: (...any) -> ...any) -> MockSpy,
	mockClear: (self: MockSpy) -> MockSpy,
	mockReset: (self: MockSpy) -> MockSpy,
}

export type Arbitrary<T> = {
	_isArb: boolean,
	edges: () -> { T },
	generate: (rng: () -> number) -> T,
	shrink: (value: T) -> { T },
}

export type PropertyOptions = {
	runs: number?,
	seed: number?,
	maxShrinks: number?,
}

export type ChaosFaults = {
	crash: (boolean | number)?,
	shutdown: (boolean | number)?,
	errors: (boolean | number)?,
	lostReplies: (boolean | number)?,
	crashDuringSave: (boolean | number)?,
	lostMessages: (boolean | number)?,
	slow: (boolean | number)?,
}

export type ChaosWorld = {
	seed: number,
	model: { [any]: any },
	players: { any },
	crashes: number,
	server: any,
	Now: (self: ChaosWorld) -> number,
	Saved: (self: ChaosWorld, store: string, key: any, scope: string?) -> any,
	Seed: (self: ChaosWorld, store: string, key: any, value: any, scope: string?) -> (),
	WaitUntil: (self: ChaosWorld, condition: () -> any, timeout: number?) -> any,
}

export type ChaosOptions = {
	servers: number?,
	players: number?,
	steps: number?,
	runs: number?,
	seed: number?,
	settle: number?,
	maxShrinks: number?,
	lostUpdates: boolean?,
	faults: (ChaosFaults | boolean)?,
	limits: (boolean | number)?,
	start: ((server: any, world: ChaosWorld) -> ())?,
	actions: { [string]: (player: any, server: any, world: ChaosWorld) -> () }?,
	check: ((world: ChaosWorld) -> ())?,
}

export type BenchOptions = {
	warmup: number?,
	iterations: number?,
	timeMs: number?,
	time: number?,
}

export type SandboxClock = {
	Now: (self: SandboxClock) -> number,
	Advance: (self: SandboxClock, seconds: number, step: number?) -> (),
	Step: (self: SandboxClock, dt: number?) -> (),
	Flush: (self: SandboxClock) -> (),
	Reset: (self: SandboxClock) -> (),
}

export type SandboxEnv = {
	game: any,
	workspace: any,
	Clock: SandboxClock,
	Players: any,
	DataStore: any,
	MemoryStore: any,
	RunService: any,
	CollectionService: any,
	HttpService: any,
	MarketplaceService: any,
	MessagingService: any,
	UserInputService: any,
	ContextActionService: any,
	AnalyticsService: any,
	TeleportService: any,
	PolicyService: any,
	ReplicatedStorage: any,
	ServerStorage: any,
	ServerScriptService: any,
	require: (self: SandboxEnv, target: any) -> any,
	RunScript: (self: SandboxEnv, target: any) -> any,
	Find: (self: SandboxEnv, path: string) -> any,
	GetRemote: (self: SandboxEnv, path: string) -> any,
	SetContext: (self: SandboxEnv, context: "server" | "client") -> (),
	SetPlaceInfo: (self: SandboxEnv, info: { [string]: any }) -> (),
	CreateClient: (self: SandboxEnv, localPlayer: any) -> any,
}

export type SandboxApi = SandboxEnv & {
	new: (projectPath: string?) -> SandboxEnv,
	create: () -> SandboxEnv,
	fromRojo: (projectPath: string) -> SandboxEnv,
	fromPlace: (placePath: string) -> SandboxEnv,
	fromDefault: () -> SandboxEnv,
	reset: () -> SandboxEnv,
	TriggerBindToClose: (maxBudget: number?) -> (),
}

declare describe: typeof(setmetatable(
	{} :: {
		skip: (name: string, fn: () -> ()) -> (),
		only: (name: string, fn: () -> ()) -> (),
	},
	{} :: {
		__call: (self: any, name: string, fn: () -> ()) -> (),
	}
))

declare test: typeof(setmetatable(
	{} :: {
		skip: (name: string, fn: () -> ()) -> (),
		only: (name: string, fn: () -> ()) -> (),
		todo: (name: string) -> (),
		failing: (name: string, fn: () -> ()) -> (),
		each: (cases: { any }) -> (name: string, fn: (...any) -> ()) -> (),
		prop: <T>(name: string, schema: Arbitrary<T> | { [string]: Arbitrary<any> }, fn: (sample: T) -> (), opts: PropertyOptions?) -> (),
		chaos: (name: string, options: ChaosOptions) -> (),
	},
	{} :: {
		__call: (self: any, name: string, fn: () -> ()) -> (),
	}
))

declare it: typeof(test)

declare function beforeAll(fn: () -> ()): ()
declare function afterAll(fn: () -> ()): ()
declare function beforeEach(fn: () -> ()): ()
declare function afterEach(fn: () -> ()): ()

declare expect: typeof(setmetatable(
	{} :: {
		anything: () -> any,
		any: (typeNameOrClass: any) -> any,
		objectContaining: (fields: { [any]: any }) -> any,
		arrayContaining: (items: { any }) -> any,
		stringContaining: (text: string) -> any,
		stringMatching: (pattern: string) -> any,
		extend: (matchers: { [string]: (...any) -> any }) -> (),
	},
	{} :: {
		__call: (self: any, actual: any) -> ExpectMatchers,
	}
))

declare function bench(name: string, fn: () -> (), opts: BenchOptions?): ()

declare mock: {
	fn: (defaultImpl: ((...any) -> ...any)?) -> MockSpy,
}

declare arb: {
	int: (min: number?, max: number?) -> Arbitrary<number>,
	number: (min: number?, max: number?) -> Arbitrary<number>,
	exploitNumber: () -> Arbitrary<number>,
	string: (maxLen: number?) -> Arbitrary<string>,
	bool: () -> Arbitrary<boolean>,
	oneOf: <T>(choices: { T }) -> Arbitrary<T>,
	array: <T>(elem: Arbitrary<T>, minOrMaxLen: number?, maxLen: number?) -> Arbitrary<{ T }>,
	record: (schema: { [string]: Arbitrary<any> }) -> Arbitrary<{ [string]: any }>,
}

declare sandbox: SandboxApi
