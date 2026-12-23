import { type Profile, getActiveProfile } from "@bpmnkit/profiles"
import { isLoopbackHost } from "./access.js"

/** Set to `true` to let clusters that are not on this machine use the workers and triggers. */
const REMOTE_ENV = "BPMNKIT_WORKERS_REMOTE"

let announced: string | undefined

/**
 * The active profile and its base URL, if the built-in workers and triggers serve
 * that cluster. They run commands and read files here for whoever deploys to it,
 * so a cluster on another machine has to be allowed by the user.
 */
export function getServedCluster(): { profile: Profile; baseUrl: string } | null {
	const profile = getActiveProfile()
	const baseUrl = profile?.config.baseUrl?.replace(/\/$/, "")
	// Profiles without an engine (wasm, modeler-only) have another scheme
	if (!profile || !baseUrl || !/^https?:\/\//i.test(baseUrl) || !URL.canParse(baseUrl)) return null
	const { hostname, origin } = new URL(baseUrl)
	if (isLoopbackHost(hostname) || process.env[REMOTE_ENV] === "true") return { profile, baseUrl }
	if (announced !== origin) {
		announced = origin
		console.log(
			`[worker] not serving ${origin}: it is not on this machine. Set ${REMOTE_ENV}=true to allow it.`,
		)
	}
	return null
}
