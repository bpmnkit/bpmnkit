import { ToastProvider, useToast } from "@cascivo/react"
import { TooltipProvider } from "@radix-ui/react-tooltip"
import { QueryClientProvider } from "@tanstack/react-query"
import type { ComponentType } from "preact"
import { Suspense, lazy } from "preact/compat"
import { useEffect } from "preact/hooks"
import { Route, Router, Switch } from "wouter"
import { queryClient } from "./api/queryClient.js"
import { WelcomeModal } from "./components/WelcomeModal.js"
import { Shell } from "./layout/Shell.js"
import { bindToast } from "./stores/toast.js"

// Route-level code splitting keeps the heavy editor/canvas deps out of the entry chunk.
const page = <K extends string>(load: () => Promise<Record<K, ComponentType>>, k: K) =>
	lazy(() => load().then((m) => ({ default: m[k] })))
const Dashboard = page(() => import("./pages/Dashboard.js"), "Dashboard")
const DecisionDetail = page(() => import("./pages/DecisionDetail.js"), "DecisionDetail")
const Decisions = page(() => import("./pages/Decisions.js"), "Decisions")
const DefinitionDetail = page(() => import("./pages/DefinitionDetail.js"), "DefinitionDetail")
const Definitions = page(() => import("./pages/Definitions.js"), "Definitions")
const IncidentDetail = page(() => import("./pages/IncidentDetail.js"), "IncidentDetail")
const Incidents = page(() => import("./pages/Incidents.js"), "Incidents")
const InstanceDetail = page(() => import("./pages/InstanceDetail.js"), "InstanceDetail")
const Instances = page(() => import("./pages/Instances.js"), "Instances")
const ModelDetail = page(() => import("./pages/ModelDetail.js"), "ModelDetail")
const ModelDiff = page(() => import("./pages/ModelDiff.js"), "ModelDiff")
const Models = page(() => import("./pages/Models.js"), "Models")
const NotFound = page(() => import("./pages/NotFound.js"), "NotFound")
const RunHistory = page(() => import("./pages/RunHistory.js"), "RunHistory")
const Settings = page(() => import("./pages/Settings.js"), "Settings")
const TaskDetail = page(() => import("./pages/TaskDetail.js"), "TaskDetail")
const Tasks = page(() => import("./pages/Tasks.js"), "Tasks")

// Bridges cascivo's hook-only `useToast().toast` into the imperative `toast.*`
// helper so non-component call sites can enqueue toasts.
function ToastBridge() {
	const { toast } = useToast()
	useEffect(() => {
		bindToast(toast)
	}, [toast])
	return null
}

export function App() {
	return (
		<QueryClientProvider client={queryClient}>
			<TooltipProvider>
				<ToastProvider>
					<ToastBridge />
					<Router>
						<Shell>
							<Suspense
								fallback={<div className="ds-page ds-datum text-muted text-xs">Loading…</div>}
							>
								<Switch>
									<Route path="/" component={Dashboard} />
									<Route path="/models" component={Models} />
									<Route path="/models/diff" component={ModelDiff} />
									<Route path="/models/:id" component={ModelDetail} />
									<Route path="/definitions" component={Definitions} />
									<Route path="/definitions/:key" component={DefinitionDetail} />
									<Route path="/instances" component={Instances} />
									<Route path="/instances/:key" component={InstanceDetail} />
									<Route path="/incidents" component={Incidents} />
									<Route path="/incidents/:key" component={IncidentDetail} />
									<Route path="/tasks" component={Tasks} />
									<Route path="/tasks/:key" component={TaskDetail} />
									<Route path="/decisions" component={Decisions} />
									<Route path="/decisions/:key" component={DecisionDetail} />
									<Route path="/run-history" component={RunHistory} />
									<Route path="/settings" component={Settings} />
									<Route component={NotFound} />
								</Switch>
							</Suspense>
						</Shell>
					</Router>
					<WelcomeModal />
				</ToastProvider>
			</TooltipProvider>
		</QueryClientProvider>
	)
}
