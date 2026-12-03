/** Scopes an API token can carry. `c8:<env>` allows the C8 API of one environment. */
export type Scope = "admin" | "build" | "deploy" | `c8:${string}`

/** Who is calling. Access users and the bootstrap token hold every scope. */
export type Principal =
	| { kind: "access"; email: string; sub: string }
	| { kind: "token"; tokenId: string; name: string; scopes: readonly Scope[] }
	| { kind: "bootstrap" }

/** Source of Access signing keys (`https://<team>/cdn-cgi/access/certs`); faked in tests. */
export interface JwksSource {
	keys(): Promise<readonly JsonWebKey[]>
}
