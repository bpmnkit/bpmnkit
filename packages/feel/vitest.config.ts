import { defineConfig } from "vitest/config"

export default defineConfig({
	test: {
		include: ["tests/**/*.test.ts"],
		// The tests of the evaluation limits run a whole budget: seconds alone, far longer on a
		// runner that tests every package at once.
		testTimeout: 60_000,
	},
})
