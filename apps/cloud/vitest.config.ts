import { defineConfig } from "vitest/config"

// Plain Node, as apps/drop: D1 is node:sqlite running the real migrations, R2 and Durable
// Objects are in-memory fakes (tests/helpers). The Worker is called through `createApp`.
export default defineConfig({
	test: {
		include: ["tests/**/*.test.ts"],
	},
})
