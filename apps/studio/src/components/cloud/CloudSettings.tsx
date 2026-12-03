import { Input } from "@cascivo/react"
import { useState } from "preact/hooks"
import { useCloudStore } from "../../stores/cloud.js"
import { useClusterStore } from "../../stores/cluster.js"
import { Button } from "../ui/button.js"

export function CloudSettings() {
	const endpoint = useCloudStore((s) => s.endpoint)
	const token = useCloudStore((s) => s.token)
	const env = useCloudStore((s) => s.env)
	const configure = useCloudStore((s) => s.configure)
	const loadProfiles = useClusterStore((s) => s.loadProfiles)
	const [e, setE] = useState(endpoint)
	const [t, setT] = useState(token)
	const [v, setV] = useState(env)

	return (
		<section className="mb-6">
			<div className="ds-head">
				<span className="ds-eyebrow">CL</span>
				<h2 className="ds-title text-base">Cloud</h2>
			</div>
			<p className="ds-lede mb-3">
				Control plane for building and deploying processes. Leave the token empty when Cloudflare
				Access protects the endpoint.
			</p>
			<div className="flex flex-col gap-2">
				<Input
					value={e}
					onInput={(ev) => setE((ev.target as HTMLInputElement).value)}
					placeholder="https://cloud.example.com"
					aria-label="Control plane URL"
				/>
				<Input
					value={t}
					type="password"
					onInput={(ev) => setT((ev.target as HTMLInputElement).value)}
					placeholder="API token"
					aria-label="API token"
				/>
				<Input
					value={v}
					onInput={(ev) => setV((ev.target as HTMLInputElement).value)}
					placeholder="default"
					aria-label="Environment"
				/>
				<div>
					<Button
						onClick={() => {
							configure({ endpoint: e.trim(), token: t.trim(), env: v.trim() || "default" })
							void loadProfiles()
						}}
					>
						Save
					</Button>
				</div>
			</div>
			<code className="ds-code mt-2">profile: cloud:{env}</code>
		</section>
	)
}
