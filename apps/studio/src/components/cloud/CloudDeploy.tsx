import { useEffect, useMemo, useState } from "preact/hooks"
import { useLocation } from "wouter"
import { proxyPost } from "../../api/client.js"
import {
	type CompileDiagnostics,
	cloudProfileName,
	compileDiagnostics,
	hasBlockingDiagnostic,
	startInstanceBody,
} from "../../api/cloud.js"
import { useCloudStore } from "../../stores/cloud.js"
import { useClusterStore } from "../../stores/cluster.js"
import { toast } from "../../stores/toast.js"

interface Props {
	getXml: () => string | null
	dmns: { name: string; xml: string }[]
}

const processIdOf = (xml: string): string | undefined =>
	/<bpmn:?process[^>]*\bid="([^"]+)"/.exec(xml)?.[1]

export function CloudDeploy({ getXml, dmns }: Props) {
	const endpoint = useCloudStore((s) => s.endpoint)
	const env = useCloudStore((s) => s.env)
	const builds = useCloudStore((s) => s.builds)
	const logs = useCloudStore((s) => s.logs)
	const deployments = useCloudStore((s) => s.deployments)
	const activeBuildId = useCloudStore((s) => s.activeBuildId)
	const error = useCloudStore((s) => s.error)
	const mockWorker = useCloudStore((s) => s.mockWorker)
	const build = useCloudStore((s) => s.build)
	const deploy = useCloudStore((s) => s.deploy)
	const act = useCloudStore((s) => s.act)
	const openBuild = useCloudStore((s) => s.openBuild)
	const refresh = useCloudStore((s) => s.refreshDeployments)
	const setMockWorker = useCloudStore((s) => s.setMockWorker)
	const setActiveProfile = useClusterStore((s) => s.setActiveProfile)
	const [, navigate] = useLocation()
	const [diag, setDiag] = useState<CompileDiagnostics | null>(null)
	const [vars, setVars] = useState("{}")

	useEffect(() => {
		if (endpoint) void refresh()
	}, [endpoint, refresh])

	const xml = getXml()
	useEffect(() => {
		if (xml) void compileDiagnostics(xml).then(setDiag)
	}, [xml])

	const pid = xml ? processIdOf(xml) : undefined
	const mine = useMemo(() => deployments.filter((d) => d.processId === pid), [deployments, pid])
	const current = mine.find((d) => d.status === "active") ?? mine[0]
	const drawer = activeBuildId ? builds[activeBuildId] : undefined
	const blocked = diag ? hasBlockingDiagnostic(diag) : false
	const lastBuild = Object.values(builds).at(-1)
	const jobTypes = lastBuild?.jobTypes ?? []

	if (!endpoint) {
		return (
			<div>
				<p className="ds-label mb-2">Cloud</p>
				<p className="ds-lede">Set the control plane URL in Settings → Cloud.</p>
			</div>
		)
	}

	async function onBuild() {
		const src = getXml()
		if (src) await build({ bpmn: src, dmn: dmns })
	}

	async function onStart() {
		let variables: Record<string, unknown> = {}
		try {
			if (vars.trim()) variables = JSON.parse(vars)
		} catch {
			toast.error("Variables must be valid JSON")
			return
		}
		if (!pid) return
		setActiveProfile(cloudProfileName(env))
		try {
			const r = await proxyPost<{ processInstanceKey: string }>(
				"/api/process-instances",
				startInstanceBody(pid, variables),
			)
			navigate(`/instances/${r.processInstanceKey}`)
		} catch (e) {
			toast.error(e instanceof Error ? e.message : String(e))
		}
	}

	return (
		<div className="flex flex-col gap-3">
			<p className="ds-label">Cloud · {env}</p>

			{diag?.available === false && <p className="ds-lede">{diag.reason}</p>}
			{diag?.available && diag.diagnostics.length > 0 && (
				<ul className="text-xs font-mono">
					{diag.diagnostics.map((d, i) => (
						<li key={`${d.elementId ?? ""}${i}`}>
							[{d.severity}] {d.message}
						</li>
					))}
				</ul>
			)}

			<button
				type="button"
				className="ds-btn"
				disabled={blocked}
				title={blocked ? "Unsupported elements block deploy" : undefined}
				onClick={() => void onBuild()}
			>
				Deploy to cloud
			</button>
			{error && <p className="text-xs font-mono text-red-500">{error}</p>}

			{drawer && (
				<div className="ds-card p-2" data-testid="build-drawer">
					<div className="flex justify-between text-xs font-mono">
						<span>
							build {drawer.id.slice(0, 8)} · {drawer.status}
						</span>
						<button type="button" className="ds-btn text-xs" onClick={() => openBuild(null)}>
							Close
						</button>
					</div>
					<pre className="text-xs max-h-48 overflow-auto">
						{(logs[drawer.id] ?? []).map((l) => l.line).join("\n")}
					</pre>
					{drawer.status === "succeeded" && (
						<button type="button" className="ds-btn text-xs" onClick={() => void deploy(drawer.id)}>
							Deploy build
						</button>
					)}
					{drawer.status === "failed" &&
						(drawer.diagnostics ?? []).map((d, i) => (
							<p key={`${d.message}${i}`} className="text-xs font-mono">
								{d.message}
							</p>
						))}
				</div>
			)}

			{current && (
				<div className="ds-card p-2 text-xs font-mono" data-testid="deployment-row">
					<div>
						v{current.version} · {current.status} · {current.machineState ?? "?"} ·{" "}
						{current.activeInstances ?? 0} active
					</div>
					<div className="flex gap-2 mt-1">
						<button
							type="button"
							className="ds-btn text-xs"
							onClick={() => void act(current.id, "rollback")}
						>
							Rollback
						</button>
						{current.status === "stopped" ? (
							<button
								type="button"
								className="ds-btn text-xs"
								onClick={() => void act(current.id, "start")}
							>
								Start
							</button>
						) : (
							<button
								type="button"
								className="ds-btn text-xs"
								onClick={() => void act(current.id, "stop")}
							>
								Stop
							</button>
						)}
					</div>
					{current.status === "active" && (
						<div className="mt-2 flex flex-col gap-1">
							<textarea
								className="ds-code"
								aria-label="Instance variables"
								value={vars}
								onInput={(e) => setVars((e.target as HTMLTextAreaElement).value)}
							/>
							<button type="button" className="ds-btn text-xs" onClick={() => void onStart()}>
								Start instance
							</button>
						</div>
					)}
				</div>
			)}

			<label className="text-xs font-mono flex items-center gap-2">
				<input
					type="checkbox"
					checked={mockWorker}
					disabled={jobTypes.length === 0}
					onChange={(e) => setMockWorker((e.target as HTMLInputElement).checked, jobTypes)}
				/>
				Mock worker (completes {jobTypes.length ? jobTypes.join(", ") : "service-task"} jobs)
			</label>
		</div>
	)
}
