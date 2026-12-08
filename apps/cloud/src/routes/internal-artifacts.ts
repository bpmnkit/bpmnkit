import { constantTimeEqual } from "../auth/index.js"
import { claimUploadToken, deploymentAllowsArtifact, getUploadAuth } from "../db/builds.js"
import { HttpError, json } from "../http.js"
import { sha256Hex } from "../ids.js"
import type { Ctx, Route } from "../router.js"

const MAX_ARTIFACT_BYTES = 64 * 1024 * 1024

function bearer(request: Request): string {
	const token = /^Bearer\s+(\S+)$/i.exec(request.headers.get("authorization") ?? "")?.[1]
	if (token === undefined) throw new HttpError(401, "missing bearer token")
	return token
}

/** Upload by the builder with its per-build, single-use token. */
async function upload(c: Ctx): Promise<Response> {
	const token = bearer(c.request)
	const id = c.params.id as string
	const auth = await getUploadAuth(c.env.DB, id)
	if (auth === null) throw new HttpError(404, `build ${id} not found`)
	const tokenHash = await sha256Hex(token)
	if (
		auth.tokenHash === null ||
		!(await constantTimeEqual(tokenHash, auth.tokenHash)) ||
		auth.expiresAt === null ||
		auth.expiresAt <= c.deps.now()
	) {
		throw new HttpError(403, "upload token is invalid, used or expired")
	}
	if (auth.status !== "running") throw new HttpError(403, `build is ${auth.status}, not running`)

	if (Number(c.request.headers.get("content-length") ?? 0) > MAX_ARTIFACT_BYTES) {
		throw new HttpError(413, "artifact exceeds 64 MB")
	}
	// WebCrypto cannot hash incrementally, so the artifact is buffered; the cap keeps that bounded.
	const bytes = new Uint8Array(await c.request.arrayBuffer())
	if (bytes.length > MAX_ARTIFACT_BYTES) throw new HttpError(413, "artifact exceeds 64 MB")
	const sha = await sha256Hex(bytes)
	const expected = c.params.sha256
	if (expected !== undefined && expected.toLowerCase() !== sha) {
		throw new HttpError(422, `body hashes to ${sha}, not ${expected}`)
	}
	if (!(await claimUploadToken(c.env.DB, id, tokenHash, sha))) {
		throw new HttpError(403, "upload token is invalid, used or expired")
	}
	await c.env.BUCKET.put(`artifacts/${sha}`, bytes, {
		httpMetadata: { contentType: "application/octet-stream" },
	})
	return json({ sha256: sha, size: bytes.length }, { status: 201 })
}

/** Download by a runner holding its deployment's `bkd_` token. */
async function download(c: Ctx): Promise<Response> {
	const token = bearer(c.request)
	const sha = (c.params.sha256 as string).toLowerCase()
	if (
		!token.startsWith("bkd_") ||
		!(await deploymentAllowsArtifact(c.env.DB, await sha256Hex(token), sha))
	) {
		throw new HttpError(403, "token does not grant this artifact")
	}
	const object = await c.env.BUCKET.get(`artifacts/${sha}`)
	if (object === null) throw new HttpError(404, "artifact not found")
	return new Response(object.body, {
		headers: { "content-type": "application/octet-stream", "content-length": String(object.size) },
	})
}

const uploadRoutes: Route[] = (["PUT", "POST"] as const).flatMap((method) => [
	{ method, path: "/internal/builds/:id/artifact", access: "internal", handler: upload },
	{ method, path: "/internal/builds/:id/artifact/:sha256", access: "internal", handler: upload },
])

export const internalArtifactRoutes: Route[] = [
	...uploadRoutes,
	{ method: "GET", path: "/internal/artifacts/:sha256", access: "internal", handler: download },
]
