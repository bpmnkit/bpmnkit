import {
	KeyboardHandler,
	OverlayManager,
	ViewportController,
	computeDiagramBounds,
	createDefs,
	createGrid,
	injectStyles,
	render,
} from "@bpmnkit/canvas"
import type {
	CanvasApi,
	CanvasEvents,
	CanvasPlugin,
	FitMode,
	ImportWarnings,
	RenderedEdge,
	RenderedShape,
	ScreenBox,
	Theme,
	ViewportState,
} from "@bpmnkit/canvas"
import {
	Bpmn,
	allLanes,
	applyAutoLayout,
	checkDiCompleteness,
	collectLabelStyles,
	labelFontCss,
	primaryProcess,
	resolveLabelFont,
} from "@bpmnkit/core"
import type {
	BpmnBounds,
	BpmnDefinitions,
	BpmnFlowElement,
	BpmnSequenceFlow,
	DiColor,
} from "@bpmnkit/core"
import { CommandStack } from "./command-stack.js"
import { injectEditorStyles } from "./css.js"
import {
	closestPort,
	computeWaypoints,
	computeWaypointsAvoiding,
	computeWaypointsWithPorts,
	diagramToScreen,
	edgeLabelBounds,
	labelBoundsForPosition,
	portFromWaypoint,
	screenToDiagram,
} from "./geometry.js"
import { defaultTranslate } from "./i18n.js"
import type { Translate } from "./i18n.js"
import { newIdSeed } from "./id.js"
import { LABEL_FONT_FAMILY, LABEL_FONT_SIZE, LabelEditor } from "./label-editor.js"
import {
	connectionKind,
	copyElements,
	createEmptyDefinitions,
	insertEdgeWaypoint,
	moveEdgeSegment,
	moveEdgeWaypoint,
	nameOf,
} from "./modeling.js"
import type { Clipboard } from "./modeling.js"
import { type EditorOp, applyOp } from "./ops.js"
import { OverlayRenderer } from "./overlay.js"
import { canAttach, canConnect, canMorph, canResize } from "./rules.js"
import { EditorStateMachine } from "./state-machine.js"
import type { Callbacks } from "./state-machine.js"
import { canAddLane, canDivideLanes, newPoolBounds, poolRefused } from "./swimlane-create.js"
import { resizableSwimlanes, swimlaneResizeBounds } from "./swimlane-resize.js"
import {
	POOL_HEADER,
	dataAssociationEnds,
	edgeEnds,
	lockedIds,
	poolHolds,
	primaryFirst,
	primaryPlane,
	swimlaneIds,
	unmovableIds,
	withPrimaryFirst,
} from "./swimlanes.js"
import type {
	CreateShapeType,
	DiagPoint,
	EditorEvents,
	EditorOptions,
	HandleDir,
	HitResult,
	LabelPosition,
	PortDir,
	Tool,
} from "./types.js"

const NS = "http://www.w3.org/2000/svg"
let _instanceCounter = 0

/**
 * Scores a search element against a lowercased query. Higher is better; 0 means
 * no match. A word-prefix hit on the name outranks a name substring, which
 * outranks an id or type match.
 */
function scoreSearch(q: string, name: string, id: string, type: string): number {
	if (name) {
		if (name === q) return 120
		if (name.split(/\s+/).some((w) => w.startsWith(q))) return 100
		if (name.includes(q)) return 60
	}
	if (id.includes(q)) return 30
	if (type.includes(q)) return 10
	return 0
}

function defaultBounds(
	type: CreateShapeType,
	cx: number,
	cy: number,
): { x: number; y: number; width: number; height: number } {
	switch (type) {
		case "startEvent":
		case "messageStartEvent":
		case "timerStartEvent":
		case "conditionalStartEvent":
		case "signalStartEvent":
		case "endEvent":
		case "messageEndEvent":
		case "escalationEndEvent":
		case "errorEndEvent":
		case "compensationEndEvent":
		case "signalEndEvent":
		case "terminateEndEvent":
		case "intermediateThrowEvent":
		case "intermediateCatchEvent":
		case "messageCatchEvent":
		case "messageThrowEvent":
		case "timerCatchEvent":
		case "escalationThrowEvent":
		case "conditionalCatchEvent":
		case "linkCatchEvent":
		case "linkThrowEvent":
		case "compensationThrowEvent":
		case "signalCatchEvent":
		case "signalThrowEvent":
			return { x: cx - 18, y: cy - 18, width: 36, height: 36 }
		case "exclusiveGateway":
		case "parallelGateway":
		case "inclusiveGateway":
		case "eventBasedGateway":
		case "complexGateway":
			return { x: cx - 25, y: cy - 25, width: 50, height: 50 }
		case "subProcess":
		case "adHocSubProcess":
		case "transaction":
			return { x: cx - 100, y: cy - 60, width: 200, height: 120 }
		case "textAnnotation":
			return { x: cx - 50, y: cy - 25, width: 100, height: 50 }
		default:
			return { x: cx - 50, y: cy - 40, width: 100, height: 80 }
	}
}

function resolveEventPaletteType(bpmnType: string, defType: string): string {
	if (bpmnType === "startEvent") {
		if (defType === "message") return "messageStartEvent"
		if (defType === "timer") return "timerStartEvent"
		if (defType === "conditional") return "conditionalStartEvent"
		if (defType === "signal") return "signalStartEvent"
	}
	if (bpmnType === "endEvent") {
		if (defType === "message") return "messageEndEvent"
		if (defType === "escalation") return "escalationEndEvent"
		if (defType === "error") return "errorEndEvent"
		if (defType === "compensate") return "compensationEndEvent"
		if (defType === "signal") return "signalEndEvent"
		if (defType === "terminate") return "terminateEndEvent"
	}
	if (bpmnType === "intermediateCatchEvent") {
		if (defType === "message") return "messageCatchEvent"
		if (defType === "timer") return "timerCatchEvent"
		if (defType === "conditional") return "conditionalCatchEvent"
		if (defType === "link") return "linkCatchEvent"
		if (defType === "signal") return "signalCatchEvent"
	}
	if (bpmnType === "intermediateThrowEvent") {
		if (defType === "message") return "messageThrowEvent"
		if (defType === "escalation") return "escalationThrowEvent"
		if (defType === "link") return "linkThrowEvent"
		if (defType === "compensate") return "compensationThrowEvent"
		if (defType === "signal") return "signalThrowEvent"
	}
	return bpmnType
}

const INTERMEDIATE_EVENT_TYPES = new Set<CreateShapeType>([
	"intermediateThrowEvent",
	"intermediateCatchEvent",
	"messageCatchEvent",
	"messageThrowEvent",
	"timerCatchEvent",
	"escalationThrowEvent",
	"conditionalCatchEvent",
	"linkCatchEvent",
	"linkThrowEvent",
	"compensationThrowEvent",
	"signalCatchEvent",
	"signalThrowEvent",
])

function isIntermediateEventType(type: CreateShapeType): boolean {
	return INTERMEDIATE_EVENT_TYPES.has(type)
}

function snapToBoundary(
	center: DiagPoint,
	hostBounds: { x: number; y: number; width: number; height: number },
	r: number,
): { x: number; y: number; width: number; height: number } {
	// Clamp center to host boundary and return event bounds
	const left = hostBounds.x
	const right = hostBounds.x + hostBounds.width
	const top = hostBounds.y
	const bottom = hostBounds.y + hostBounds.height

	// Find the nearest point on the rect border
	const clampedX = Math.max(left, Math.min(right, center.x))
	const clampedY = Math.max(top, Math.min(bottom, center.y))

	// Determine which edge is closest
	const dLeft = Math.abs(center.x - left)
	const dRight = Math.abs(center.x - right)
	const dTop = Math.abs(center.y - top)
	const dBottom = Math.abs(center.y - bottom)
	const minD = Math.min(dLeft, dRight, dTop, dBottom)

	let snapX = clampedX
	let snapY = clampedY
	if (minD === dLeft) snapX = left
	else if (minD === dRight) snapX = right
	else if (minD === dTop) snapY = top
	else snapY = bottom

	// Clamp to host boundary so center is on the edge
	snapX = Math.max(left, Math.min(right, snapX))
	snapY = Math.max(top, Math.min(bottom, snapY))

	return { x: snapX - r, y: snapY - r, width: r * 2, height: r * 2 }
}

function intermediateEventDefType(type: CreateShapeType): string | null {
	switch (type) {
		case "messageCatchEvent":
		case "messageThrowEvent":
			return "message"
		case "timerCatchEvent":
			return "timer"
		case "escalationThrowEvent":
			return "escalation"
		case "conditionalCatchEvent":
			return "conditional"
		case "linkCatchEvent":
		case "linkThrowEvent":
			return "link"
		case "compensationThrowEvent":
			return "compensate"
		case "signalCatchEvent":
		case "signalThrowEvent":
			return "signal"
		default:
			return null
	}
}

/**
 * BpmnEditor — a full BPMN 2.0 diagram editor with create, move, resize,
 * connect, delete, label-edit, undo/redo, and copy/paste.
 */
/** One equal-spacing snap candidate; see BpmnEditor._spacingCandidates for the fields. */
interface SpacingEntry {
	kind: 0 | 1
	/** Snap target for the moving shape's leading (kind 0) or trailing (kind 1) edge. */
	value: number
	/** Position in the original pair scan; earlier pairs win exact ties. */
	ord: number
	a: number
	b: number
	c: number
}

interface SpacingIndex {
	shapes: RenderedShape[]
	key: string
	h0: SpacingEntry[]
	h1: SpacingEntry[]
	v0: SpacingEntry[]
	v1: SpacingEntry[]
}

/** Sort by value and drop duplicate values, keeping the earliest pair for each. */
function sortCandidates(entries: SpacingEntry[]): SpacingEntry[] {
	entries.sort((x, y) => x.value - y.value || x.ord - y.ord)
	const out: SpacingEntry[] = []
	for (const e of entries) {
		const last = out[out.length - 1]
		if (last && last.value === e.value) continue
		out.push(e)
	}
	return out
}

/**
 * The candidate strictly closer than `threshold` to its target, choosing the
 * earliest pair on exact ties — the same winner the full pair scan produced.
 */
function nearestCandidate(
	queries: Array<{ list: SpacingEntry[]; target: number }>,
	threshold: number,
): { entry: SpacingEntry; target: number } | null {
	let best: { entry: SpacingEntry; target: number; dist: number } | null = null
	for (const { list, target } of queries) {
		// Binary search for the insertion point; only the two neighbours can be nearest.
		let lo = 0
		let hi = list.length
		while (lo < hi) {
			const mid = (lo + hi) >> 1
			if ((list[mid] as SpacingEntry).value < target) lo = mid + 1
			else hi = mid
		}
		for (const i of [lo - 1, lo]) {
			const entry = list[i]
			if (!entry) continue
			const dist = Math.abs(target - entry.value)
			if (dist >= threshold) continue
			if (!best || dist < best.dist || (dist === best.dist && entry.ord < best.entry.ord)) {
				best = { entry, target, dist }
			}
		}
	}
	return best
}

/** Where the space tool started, where the pointer is, and the axis it spaces along. */
type SpacePreviewArgs = [origin: DiagPoint, current: DiagPoint, axis: "h" | "v" | null]

export class BpmnEditor {
	// ── DOM ────────────────────────────────────────────────────────────
	private readonly _id: string
	private readonly _host: HTMLElement
	private readonly _svg: SVGSVGElement
	private readonly _viewportG: SVGGElement
	private readonly _containersG: SVGGElement
	private readonly _edgesG: SVGGElement
	private readonly _shapesG: SVGGElement
	private readonly _labelsG: SVGGElement
	private readonly _overlayG: SVGGElement
	private _gridPattern: SVGPatternElement | null = null
	private _markerId = ""

	// ── Sub-systems ────────────────────────────────────────────────────
	private readonly _viewport: ViewportController
	private readonly _keyboard: KeyboardHandler
	private readonly _overlay: OverlayRenderer
	private readonly _htmlOverlays: OverlayManager
	private readonly _commandStack: CommandStack
	private readonly _stateMachine: EditorStateMachine
	private readonly _labelEditor: LabelEditor
	private readonly _plugins: CanvasPlugin[] = []

	// ── State ──────────────────────────────────────────────────────────
	private _shapes: RenderedShape[] = []
	/** id → rendered shape/edge/flow, rebuilt with every render so lookups stay O(1). */
	private readonly _shapeById = new Map<string, RenderedShape>()
	private readonly _edgeById = new Map<string, RenderedEdge>()
	private readonly _flowById = new Map<string, BpmnSequenceFlow>()
	/** Equal-spacing snap candidates for the current drag; see _spacingCandidates. */
	private _spacingIndex: SpacingIndex | null = null
	/** Pools and lanes of the rendered document: containers, never obstacles or flow ends. */
	private _swimlanes = new Set<string>()
	/** Nodes and flows of other processes, which edits skip (see `lockedIds`). */
	private _locked = new Set<string>()
	/** The pools and lanes a resize may change (`resizableSwimlanes`), refreshed on every render. */
	private _resizableSwimlanes = new Set<string>()
	/** What a move op leaves in place, so the drag preview leaves it too. */
	private _unmovable = new Set<string>()
	private _edges: RenderedEdge[] = []
	private _defs: BpmnDefinitions | null = null
	private _selectedIds: string[] = []
	private _theme: Theme
	private _fit: FitMode
	private _clipboard: Clipboard | null = null
	private _snapDelta: { dx: number; dy: number } | null = null
	private _selectedEdgeId: string | null = null
	private _edgeDropTarget: string | null = null
	private _ghostSnapCenter: DiagPoint | null = null
	private _createEdgeDropTarget: string | null = null
	private _readOnly = false
	private _isDragging = false
	/** {@link _dragged} for the drag in progress; null between drags. */
	private _dragSet: Set<string> | null = null
	/** {@link _carriedEdges} for the drag in progress; null between drags. */
	private _carriedEdgeSet: RenderedEdge[] | null = null
	private _boundaryHostId: string | null = null
	private readonly _t: Translate
	private readonly _liveRegion: HTMLDivElement
	private _lastTap: { t: number; x: number; y: number; id: string } | null = null
	private _warningBanner: HTMLElement | null = null

	// ── Events ─────────────────────────────────────────────────────────
	private readonly _listeners = new Map<string, Set<(...args: unknown[]) => void>>()

	// ── Resize observer ────────────────────────────────────────────────
	private readonly _ro: ResizeObserver

	constructor(options: EditorOptions) {
		injectStyles()
		injectEditorStyles()

		this._id = String(_instanceCounter++)
		this._t = options.translate ?? defaultTranslate

		// Resolve initial theme — localStorage overrides the options.theme when persistTheme is on.
		// The shell's default is the design system's light `--canvas` ground; `neon` stays a
		// white-label theme a host opts into.
		let initialTheme = options.theme ?? "light"
		if (options.persistTheme) {
			try {
				const stored = localStorage.getItem("bpmnkit-theme")
				if (stored === "dark" || stored === "light" || stored === "auto" || stored === "neon") {
					initialTheme = stored
				}
			} catch {
				// localStorage unavailable — fall back to options.theme
			}
		}
		this._theme = initialTheme
		this._fit = options.fit ?? "contain"

		// ── DOM ──────────────────────────────────────────────────────
		const container = options.container
		container.innerHTML = ""

		this._host = document.createElement("div")
		this._host.className = "bpmnkit-canvas-host"
		this._host.setAttribute("role", "application")
		this._host.setAttribute("aria-label", this._t("BPMN Editor"))
		this._host.setAttribute("tabindex", "0")
		this._applyTheme(this._theme)
		container.appendChild(this._host)

		// Visually-hidden live region: since the SVG is aria-hidden, this is how
		// selection and edit results reach assistive technology.
		this._liveRegion = document.createElement("div")
		this._liveRegion.className = "bpmnkit-sr-only"
		this._liveRegion.setAttribute("aria-live", "polite")
		this._liveRegion.setAttribute("aria-atomic", "true")
		this._host.appendChild(this._liveRegion)

		this._svg = document.createElementNS(NS, "svg") as SVGSVGElement
		this._svg.setAttribute("aria-hidden", "true")
		this._host.appendChild(this._svg)

		this._markerId = createDefs(this._svg, this._id)

		if (options.grid !== false) {
			this._gridPattern = createGrid(this._svg, this._id)
		}

		this._viewportG = document.createElementNS(NS, "g") as SVGGElement
		this._svg.appendChild(this._viewportG)

		this._containersG = document.createElementNS(NS, "g") as SVGGElement
		this._edgesG = document.createElementNS(NS, "g") as SVGGElement
		this._shapesG = document.createElementNS(NS, "g") as SVGGElement
		this._labelsG = document.createElementNS(NS, "g") as SVGGElement
		this._overlayG = document.createElementNS(NS, "g") as SVGGElement
		this._viewportG.appendChild(this._containersG)
		this._viewportG.appendChild(this._edgesG)
		this._viewportG.appendChild(this._shapesG)
		this._viewportG.appendChild(this._labelsG)
		this._viewportG.appendChild(this._overlayG)

		// ── Viewport controller ──────────────────────────────────────
		this._viewport = new ViewportController(
			this._host,
			this._svg,
			this._viewportG,
			this._gridPattern,
			(state) => this._emit("viewport:change", state),
		)

		// ── HTML overlays (element-anchored) ─────────────────────────
		this._htmlOverlays = new OverlayManager({
			hostEl: this._host,
			getScale: () => this._viewport.state.scale,
			getBBox: (id) => this._absoluteBBox(id),
			onViewportChange: (cb) => this.on("viewport:change", cb),
		})

		// ── Overlay ──────────────────────────────────────────────────
		this._overlay = new OverlayRenderer(this._overlayG, this._markerId)

		// ── Command stack ────────────────────────────────────────────
		this._commandStack = new CommandStack()

		// ── State machine callbacks ──────────────────────────────────
		const callbacks: Callbacks = {
			getShapes: () => [...this._shapes],
			getSelectedIds: () => [...this._selectedIds],
			getViewport: () => this._viewport.state,
			viewportDidPan: () => this._viewport.didPan,
			isResizable: (id) => this._isResizable(id),
			lockViewport: (lock) => this._viewport.lock(lock),
			setSelection: (ids) => this._setSelection(ids),
			previewTranslate: (dx, dy) => this._previewTranslate(dx, dy),
			commitTranslate: (dx, dy) => this._commitTranslate(dx, dy),
			cancelTranslate: () => this._cancelTranslate(),
			previewResize: (bounds, id) =>
				this._overlay.setResizePreview(this._resizePreview(id, bounds)),
			cancelResize: () => this._overlay.setResizePreview(null),
			commitResize: (id, bounds) => {
				this._overlay.setResizePreview(null)
				this._executeOp({ kind: "resize", id, bounds }, { label: "Resize" })
			},
			previewConnect: (ghostEnd, targetId) => {
				const src = this._connectSourceBounds()
				if (src) {
					const wps = computeWaypoints(src, {
						x: ghostEnd.x - 1,
						y: ghostEnd.y - 1,
						width: 2,
						height: 2,
					})
					this._overlay.setGhostConnection(wps, this._isConnectTargetInvalid(targetId))
				}
			},
			cancelConnect: () => this._overlay.setGhostConnection(null),
			commitConnect: (srcId, tgtId) => {
				this._overlay.setGhostConnection(null)
				this._doConnect(srcId, tgtId)
			},
			previewRubberBand: (origin, current) => this._overlay.setRubberBand(origin, current),
			cancelRubberBand: () => this._overlay.setRubberBand(null),
			commitCreate: (type, diagPoint) => this._doCreate(type, diagPoint),
			commitCreatePool: (diagPoint) => this._doCreatePool(diagPoint),
			startLabelEdit: (id) => this._startLabelEdit(id),
			setHovered: (id) => this._overlay.setHovered(id, this._shapes),
			executeDelete: (ids) => {
				this._executeOp({ kind: "delete", ids }, { label: "Delete" })
				this._setSelection([])
			},
			executeCopy: () => this._doCopy(),
			executePaste: () => this._doPaste(),
			setTool: (tool) => this.setTool(tool),
			getSelectedEdgeId: () => this._selectedEdgeId,
			setEdgeSelected: (edgeId) => this._setEdgeSelected(edgeId),
			previewEndpointMove: (edgeId, isStart, diagPoint) =>
				this._previewEndpointMove(edgeId, isStart, diagPoint),
			commitEndpointMove: (edgeId, isStart, diagPoint) =>
				this._commitEndpointMove(edgeId, isStart, diagPoint),
			cancelEndpointMove: () => {
				this._overlay.setEndpointDragGhost(null)
				if (this._selectedEdgeId) {
					const edge = this._edgeById.get(this._selectedEdgeId)
					this._overlay.setEdgeEndpoints(edge?.edge.waypoints ?? null, this._selectedEdgeId)
				}
			},
			previewWaypointInsert: (edgeId, segIdx, pt) => {
				if (!this._defs) return
				const snap = this._snapWaypoint(pt)
				// The same view applyOp edits, so the preview is the edge that will move.
				const preview = insertEdgeWaypoint(primaryFirst(this._defs), edgeId, segIdx, snap.pt)
				const edge = preview.diagrams[0]?.plane.edges.find((e) => e.bpmnElement === edgeId)
				this._overlay.setEndpointDragGhost(edge?.waypoints ?? null)
				this._overlay.setAlignmentGuides(snap.guides)
			},
			commitWaypointInsert: (edgeId, segIdx, pt) => {
				this._overlay.setEndpointDragGhost(null)
				this._overlay.setAlignmentGuides([])
				const snap = this._snapWaypoint(pt)
				this._executeOp(
					{ kind: "insertWaypoint", edgeId, segIdx, point: snap.pt },
					{ label: "Add waypoint" },
				)
			},
			cancelWaypointInsert: () => {
				this._overlay.setEndpointDragGhost(null)
				this._overlay.setAlignmentGuides([])
			},
			previewWaypointMove: (edgeId, wpIdx, pt) => {
				if (!this._defs) return
				const snap = this._snapWaypoint(pt)
				const preview = moveEdgeWaypoint(primaryFirst(this._defs), edgeId, wpIdx, snap.pt)
				const edge = preview.diagrams[0]?.plane.edges.find((e) => e.bpmnElement === edgeId)
				this._overlay.setEndpointDragGhost(edge?.waypoints ?? null)
				this._overlay.setAlignmentGuides(snap.guides)
			},
			commitWaypointMove: (edgeId, wpIdx, pt) => {
				this._overlay.setEndpointDragGhost(null)
				this._overlay.setAlignmentGuides([])
				const snap = this._snapWaypoint(pt)
				this._executeOp(
					{ kind: "moveWaypoint", edgeId, wpIdx, point: snap.pt },
					{ label: "Move waypoint" },
				)
			},
			cancelWaypointMove: () => {
				this._overlay.setEndpointDragGhost(null)
				this._overlay.setAlignmentGuides([])
			},
			previewSegmentMove: (edgeId, segIdx, isHoriz, delta) => {
				if (!this._defs) return
				const preview = moveEdgeSegment(primaryFirst(this._defs), edgeId, segIdx, isHoriz, delta)
				const edge = preview.diagrams[0]?.plane.edges.find((e) => e.bpmnElement === edgeId)
				this._overlay.setEndpointDragGhost(edge?.waypoints ?? null)
			},
			commitSegmentMove: (edgeId, segIdx, isHoriz, delta) => {
				this._overlay.setEndpointDragGhost(null)
				this._executeOp(
					{ kind: "moveSegment", edgeId, segIdx, isHoriz, delta },
					{ label: "Move segment" },
				)
			},
			cancelSegmentMove: () => {
				this._overlay.setEndpointDragGhost(null)
			},
			showEdgeHoverDot: (pt) => {
				this._overlay.setEdgeHoverDot(pt)
			},
			hideEdgeHoverDot: () => {
				this._overlay.setEdgeHoverDot(null)
			},
			showEdgeWaypointBalls: (edgeId) => {
				const edge = this._edgeById.get(edgeId)
				if (edge) this._overlay.setEdgeWaypointBalls(edge.edge.waypoints, edgeId)
			},
			hideEdgeWaypointBalls: () => {
				this._overlay.setEdgeWaypointBalls(null, null)
			},
			previewSpace: (origin, current, axis) => this._queueSpacePreview(origin, current, axis),
			commitSpace: (origin, current, axis) => this._commitSpace(origin, current, axis),
			cancelSpace: () => this._cancelSpace(),
		}

		this._stateMachine = new EditorStateMachine(callbacks)

		// ── Label editor ─────────────────────────────────────────────
		this._labelEditor = new LabelEditor(
			this._host,
			(id, text) => {
				this._executeOp(
					{ kind: "rename", id, name: text },
					{ label: "Rename", coalesceKey: `label:${id}` },
				)
				this._stateMachine.setMode({ mode: "select", sub: { name: "idle", hoveredId: null } })
			},
			() => {
				this._stateMachine.setMode({ mode: "select", sub: { name: "idle", hoveredId: null } })
			},
		)

		// ── Keyboard ─────────────────────────────────────────────────
		this._keyboard = new KeyboardHandler(
			this._host,
			this._viewport,
			() => this.fitView(),
			(id) => {
				const shape = this._shapeById.get(id)
				if (shape) {
					this._emit("element:click", id, new PointerEvent("click"))
				}
			},
			(id) => this._emit("element:focus", id),
			() => this._emit("element:blur"),
		)

		this._host.addEventListener("keydown", this._onKeyDown)

		// ── Pointer events ────────────────────────────────────────────
		this._svg.addEventListener("pointerdown", this._onPointerDown)
		this._svg.addEventListener("pointermove", this._onPointerMove)
		this._svg.addEventListener("pointerup", this._onPointerUp)
		this._svg.addEventListener("pointercancel", this._onPointerCancel)
		this._svg.addEventListener("dblclick", this._onDblClick)

		// ── Plugins ───────────────────────────────────────────────────
		if (options.plugins) {
			for (const plugin of options.plugins) {
				this._installPlugin(plugin)
			}
		}

		// ── Initial diagram ───────────────────────────────────────────
		if (options.xml) {
			this.load(options.xml)
		} else {
			this.loadDefinitions(createEmptyDefinitions())
		}

		this._ro = new ResizeObserver(() => {
			// When fit:"none", the caller manages zoom explicitly — never auto-fit on resize.
			if (this._defs && this._fit !== "none") this.fitView()
		})
		this._ro.observe(this._host)

		// Persist theme changes to localStorage when requested
		if (options.persistTheme) {
			new MutationObserver(() => {
				try {
					localStorage.setItem("bpmnkit-theme", this._host.getAttribute("data-theme") ?? "light")
				} catch {
					// ignore
				}
			}).observe(this._host, { attributes: true, attributeFilter: ["data-theme"] })
		}
	}

	// ── Public API ─────────────────────────────────────────────────────

	load(xml: string): void {
		const defs = Bpmn.parse(xml)
		this.loadDefinitions(defs)
	}

	/**
	 * Apply auto-layout to the current diagram.
	 * Replaces all DI positions with freshly computed layout.
	 * The operation is undoable.
	 */
	autoLayout(): void {
		this._executeOp({ kind: "autoLayout" }, { label: "Auto-layout" })
		this.fitView()
	}

	/**
	 * Replaces the document and clears the undo history.
	 *
	 * A document with flow nodes that draws none of them is laid out first, so
	 * the first undo step already has shapes; that fires `diagram:change` once
	 * (see {@link EditorEvents}). One that draws some but not all keeps its
	 * layout, because laying out everything would throw away what a person drew:
	 * the missing elements are listed in the `diagram:load` warnings instead.
	 */
	loadDefinitions(defs: BpmnDefinitions): void {
		// Warnings describe the document as given, even once it is laid out.
		const warnings = checkDiCompleteness(defs)
		const loaded = drawsNoFlowNode(defs) ? withPrimaryFirst(defs, (d) => applyAutoLayout(d)) : defs
		this._commandStack.clear()
		this._commandStack.push(loaded)
		this._selectedIds = []
		this._htmlOverlays.clear()
		this._renderDefs(loaded, warnings)
		if (this._fit !== "none") {
			requestAnimationFrame(() => this.fitView())
		}
		this._setDuplicateIdWarning(this._getDuplicateIds(loaded))
		if (loaded !== defs) this._emit("diagram:change", loaded)
	}

	exportXml(): string {
		// A work-in-progress diagram: saving it must not depend on whether Zeebe would deploy it.
		return Bpmn.export(this._defs ?? createEmptyDefinitions(), { validate: false })
	}

	/**
	 * Enables or disables read-only mode. In read-only mode the viewport
	 * (pan + zoom) still works but all editing actions are blocked.
	 */
	setReadOnly(enabled: boolean): void {
		this._readOnly = enabled
		if (enabled) {
			this._setSelection([])
			this._overlay.setGhostCreate(null)
			this._overlay.setAlignmentGuides([])
			this._overlay.setDistanceGuides([])
			this._setCreateEdgeDropHighlight(null)
			this._ghostSnapCenter = null
			this._stateMachine.setMode({ mode: "pan" })
		} else {
			this.setTool("default")
		}
	}

	setTool(tool: Tool): void {
		if (this._readOnly) return
		this._overlay.setGhostCreate(null)
		this._boundaryHostId = null
		this._overlay.setBoundaryHostHighlight(null)
		this._overlay.setAlignmentGuides([])
		this._setCreateEdgeDropHighlight(null)
		this._ghostSnapCenter = null
		if (tool === "default") {
			this._stateMachine.setMode({ mode: "default", sub: { name: "idle", hoveredId: null } })
		} else if (tool === "select") {
			this._stateMachine.setMode({ mode: "select", sub: { name: "idle", hoveredId: null } })
		} else if (tool === "pan") {
			this._stateMachine.setMode({ mode: "pan" })
		} else if (tool === "space") {
			this._stateMachine.setMode({ mode: "space", sub: { name: "idle" } })
		} else if (tool === "create:participant") {
			this._stateMachine.setMode({ mode: "create", elementType: "participant" })
		} else {
			const elementType = tool.slice(7) as CreateShapeType
			this._stateMachine.setMode({ mode: "create", elementType })
		}
		if (tool.startsWith("create:")) {
			this._host.focus()
		}
		this._emit("editor:tool", tool)
	}

	setSelection(ids: string[]): void {
		this._setSelection(ids)
	}

	deleteSelected(): void {
		if (this._selectedIds.length === 0) return
		const ids = [...this._selectedIds]
		this._executeOp({ kind: "delete", ids }, { label: "Delete" })
		this._setSelection([])
	}

	/** Bounds of the currently-selected shapes (edges have none, and are skipped). */
	private _selectedShapeBounds(): Array<{
		id: string
		x: number
		y: number
		width: number
		height: number
	}> {
		const out: Array<{ id: string; x: number; y: number; width: number; height: number }> = []
		for (const id of this._selectedIds) {
			const shape = this._shapeById.get(id)
			if (shape) out.push({ id, ...shape.shape.bounds })
		}
		return out
	}

	/**
	 * Aligns the selected shapes along an edge or centre-line, as a single
	 * undoable command. No-op for fewer than two selected shapes.
	 */
	alignSelected(edge: "left" | "center" | "right" | "top" | "middle" | "bottom"): void {
		const bs = this._selectedShapeBounds()
		if (bs.length < 2) return
		const minLeft = Math.min(...bs.map((b) => b.x))
		const maxRight = Math.max(...bs.map((b) => b.x + b.width))
		const minTop = Math.min(...bs.map((b) => b.y))
		const maxBottom = Math.max(...bs.map((b) => b.y + b.height))

		const moves: Array<{ id: string; dx: number; dy: number }> = []
		for (const b of bs) {
			let dx = 0
			let dy = 0
			switch (edge) {
				case "left":
					dx = minLeft - b.x
					break
				case "right":
					dx = maxRight - (b.x + b.width)
					break
				case "center":
					dx = (minLeft + maxRight) / 2 - (b.x + b.width / 2)
					break
				case "top":
					dy = minTop - b.y
					break
				case "bottom":
					dy = maxBottom - (b.y + b.height)
					break
				case "middle":
					dy = (minTop + maxBottom) / 2 - (b.y + b.height / 2)
					break
			}
			if (dx !== 0 || dy !== 0) moves.push({ id: b.id, dx, dy })
		}
		if (moves.length > 0) this._executeOp({ kind: "move", moves }, { label: "Align" })
	}

	/**
	 * Distributes the selected shapes so the gaps between them are equal along
	 * the axis (the outermost two stay fixed), as a single undoable command.
	 * No-op for fewer than three selected shapes.
	 */
	distributeSelected(axis: "horizontal" | "vertical"): void {
		const bs = this._selectedShapeBounds()
		if (bs.length < 3) return
		const horiz = axis === "horizontal"
		const start = (b: (typeof bs)[number]) => (horiz ? b.x : b.y)
		const size = (b: (typeof bs)[number]) => (horiz ? b.width : b.height)

		const sorted = [...bs].sort((a, b) => start(a) + size(a) / 2 - (start(b) + size(b) / 2))
		const first = sorted[0]
		const last = sorted[sorted.length - 1]
		if (!first || !last) return
		const span = start(last) + size(last) - start(first)
		const sumSize = sorted.reduce((s, b) => s + size(b), 0)
		const gap = (span - sumSize) / (sorted.length - 1)

		const moves: Array<{ id: string; dx: number; dy: number }> = []
		let cursor = start(first) + size(first) + gap
		for (let i = 1; i < sorted.length - 1; i++) {
			const b = sorted[i]
			if (!b) continue
			const delta = cursor - start(b)
			if (delta !== 0) {
				moves.push(horiz ? { id: b.id, dx: delta, dy: 0 } : { id: b.id, dx: 0, dy: delta })
			}
			cursor += size(b) + gap
		}
		if (moves.length > 0) this._executeOp({ kind: "move", moves }, { label: "Distribute" })
	}

	/**
	 * Searches the model (recursively, including sub-process children) for
	 * elements matching `query`, ranked: a word-prefix match on the name beats a
	 * name substring, which beats an id or type match. Returns `[]` for a blank
	 * query.
	 */
	find(query: string): Array<{ id: string; label: string; type: string }> {
		const q = query.trim().toLowerCase()
		if (!q || !this._defs) return []

		const candidates: Array<{ id: string; name: string; type: string }> = []
		const walk = (els: BpmnFlowElement[]): void => {
			for (const el of els) {
				candidates.push({ id: el.id, name: el.name ?? "", type: el.type })
				if ("flowElements" in el) walk(el.flowElements)
			}
		}
		for (const proc of this._defs.processes) {
			walk(proc.flowElements)
			for (const ta of proc.textAnnotations) {
				candidates.push({ id: ta.id, name: ta.text ?? "", type: "textAnnotation" })
			}
		}
		for (const collab of this._defs.collaborations) {
			for (const p of collab.participants) {
				candidates.push({ id: p.id, name: p.name ?? "", type: "participant" })
			}
		}

		const scored: Array<{ id: string; name: string; type: string; score: number }> = []
		for (const c of candidates) {
			const score = scoreSearch(q, c.name.toLowerCase(), c.id.toLowerCase(), c.type.toLowerCase())
			if (score > 0) scored.push({ ...c, score })
		}
		scored.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name))
		return scored.map((c) => ({ id: c.id, label: c.name || c.id, type: c.type }))
	}

	undo(): void {
		const prev = this._commandStack.undo()
		if (prev) this._stepTo(prev)
	}

	redo(): void {
		const next = this._commandStack.redo()
		if (next) this._stepTo(next)
	}

	/**
	 * Moves to a document already on the command stack — an undo or a redo.
	 *
	 * It describes itself as a `snapshot` op, which is the only honest option: a
	 * step back through the stack is a state change like any other, and a
	 * listener relaying edits elsewhere that never heard about it would be
	 * silently wrong from then on. There is no smaller description available —
	 * the inverse of an op is not something the stack records.
	 */
	private _stepTo(defs: BpmnDefinitions): void {
		this._renderDefs(defs)
		this._emit("diagram:change", defs)
		this._emit("diagram:op", { kind: "snapshot", defs }, defs)
	}

	canUndo(): boolean {
		return this._commandStack.canUndo()
	}

	canRedo(): boolean {
		return this._commandStack.canRedo()
	}

	getDefinitions(): BpmnDefinitions | null {
		return this._defs
	}

	applyChange(fn: (defs: BpmnDefinitions) => BpmnDefinitions): void {
		if (this._readOnly || !this._defs) return
		this._executeOp({ kind: "snapshot", defs: fn(this._defs) })
	}

	/**
	 * The raw pan and zoom, for restoring it later.
	 *
	 * Paired with {@link setViewport} so a viewer can hand its view to an editor
	 * taking its place — without it the swap re-fits, and the diagram jumps under
	 * the cursor at the moment someone starts editing.
	 */
	getViewport(): ViewportState {
		return this._viewport.state
	}

	/** Restores a viewport captured by {@link getViewport}. */
	setViewport(state: Partial<ViewportState>): void {
		this._viewport.set(state)
	}

	fitView(padding = 40): void {
		if (!this._defs) return
		const bounds = computeDiagramBounds(this._defs, primaryPlane(this._defs))
		if (!bounds) return
		const svgW = this._svg.clientWidth
		const svgH = this._svg.clientHeight
		if (svgW === 0 || svgH === 0) return
		const dW = bounds.maxX - bounds.minX
		const dH = bounds.maxY - bounds.minY
		if (dW === 0 || dH === 0) return
		const scaleX = (svgW - padding * 2) / dW
		const scaleY = (svgH - padding * 2) / dH
		let scale = Math.min(scaleX, scaleY)
		if (this._fit === "center") scale = 1
		const tx = (svgW - dW * scale) / 2 - bounds.minX * scale
		const ty = (svgH - dH * scale) / 2 - bounds.minY * scale
		this._viewport.set({ tx, ty, scale })
	}

	/** The host element that receives the `data-theme` attribute. */
	get container(): HTMLElement {
		return this._host
	}

	getTheme(): "light" | "dark" | "neon" {
		const t = this._host.getAttribute("data-theme")
		if (t === "dark" || t === "neon") return t
		return "light"
	}

	setTheme(theme: Theme): void {
		this._theme = theme
		this._applyTheme(theme)
	}

	/** HTML overlays anchored to diagram elements (badges, tooltips, panels). */
	get overlays(): OverlayManager {
		return this._htmlOverlays
	}

	/**
	 * The resolved translation hook (from `options.translate`, or identity).
	 * Used by the HUD to localize its strings; also available to plugins.
	 */
	get translate(): Translate {
		return this._t
	}

	zoomIn(): void {
		const { width, height } = this._svg.getBoundingClientRect()
		this._viewport.zoomAt(width / 2, height / 2, 1.25)
	}

	zoomOut(): void {
		const { width, height } = this._svg.getBoundingClientRect()
		this._viewport.zoomAt(width / 2, height / 2, 0.8)
	}

	setZoom(scale: number): void {
		const { width, height } = this._svg.getBoundingClientRect()
		const vp = this._viewport.state
		const cx = (width / 2 - vp.tx) / vp.scale
		const cy = (height / 2 - vp.ty) / vp.scale
		this._viewport.set({ tx: width / 2 - cx * scale, ty: height / 2 - cy * scale, scale })
	}

	/** Selects every shape but the pools and lanes, which would only drag their content along. */
	selectAll(): void {
		this._setSelection(this._shapes.filter((s) => !this._swimlanes.has(s.id)).map((s) => s.id))
	}

	paste(): void {
		this._doPaste()
	}

	/** Copies the current selection to the clipboard and deletes it as one undo step. */
	cut(): void {
		this._doCut()
	}

	/** Pans the viewport to center on the element with the given id (preserves zoom). */
	scrollToElement(id: string): void {
		const shape = this._shapeById.get(id)
		if (!shape) return
		const { x, y, width, height } = shape.shape.bounds
		const cx = x + width / 2
		const cy = y + height / 2
		const svgW = this._svg.clientWidth
		const svgH = this._svg.clientHeight
		const { scale } = this._viewport.state
		this._viewport.set({ tx: svgW / 2 - cx * scale, ty: svgH / 2 - cy * scale, scale })
	}

	on<K extends keyof EditorEvents>(event: K, handler: EditorEvents[K]): () => void {
		let set = this._listeners.get(event)
		if (!set) {
			set = new Set()
			this._listeners.set(event, set)
		}
		set.add(handler as (...args: unknown[]) => void)
		return () => {
			const s = this._listeners.get(event)
			s?.delete(handler as (...args: unknown[]) => void)
		}
	}

	destroy(): void {
		this._dropSpaceFrame()
		this._ro.disconnect()
		this._viewport.destroy()
		this._keyboard.destroy()
		this._htmlOverlays.destroy()
		this._labelEditor.destroy()
		this._svg.removeEventListener("pointerdown", this._onPointerDown)
		this._svg.removeEventListener("pointermove", this._onPointerMove)
		this._svg.removeEventListener("pointerup", this._onPointerUp)
		this._svg.removeEventListener("pointercancel", this._onPointerCancel)
		this._svg.removeEventListener("dblclick", this._onDblClick)
		this._host.removeEventListener("keydown", this._onKeyDown)
		for (const plugin of this._plugins) plugin.uninstall?.()
		this._plugins.length = 0
		this._listeners.clear()
		this._host.remove()
	}

	// ── Private helpers ────────────────────────────────────────────────

	private _getDuplicateIds(defs: BpmnDefinitions): string[] {
		const seen = new Map<string, number>()
		const track = (id: string) => seen.set(id, (seen.get(id) ?? 0) + 1)

		const walkElements = (elements: BpmnFlowElement[], flows: BpmnSequenceFlow[]) => {
			for (const el of elements) {
				track(el.id)
				const nested = el as {
					flowElements?: BpmnFlowElement[]
					sequenceFlows?: BpmnSequenceFlow[]
				}
				if (nested.flowElements && nested.sequenceFlows) {
					walkElements(nested.flowElements, nested.sequenceFlows)
				}
			}
			for (const sf of flows) track(sf.id)
		}

		track(defs.id)
		for (const process of defs.processes) {
			track(process.id)
			walkElements(process.flowElements, process.sequenceFlows)
			for (const ann of process.textAnnotations) track(ann.id)
			for (const assoc of process.associations) track(assoc.id)
		}
		for (const diagram of defs.diagrams) {
			track(diagram.id)
			track(diagram.plane.id)
			for (const shape of diagram.plane.shapes) track(shape.id)
			for (const edge of diagram.plane.edges) track(edge.id)
		}

		return [...seen.entries()].filter(([, count]) => count > 1).map(([id]) => id)
	}

	private _setDuplicateIdWarning(duplicateIds: string[]): void {
		if (duplicateIds.length === 0) {
			this._warningBanner?.remove()
			this._warningBanner = null
			return
		}
		if (!this._warningBanner) {
			this._warningBanner = document.createElement("div")
			this._warningBanner.className = "bpmnkit-editor-warning-banner"
			this._host.appendChild(this._warningBanner)
		}
		this._warningBanner.textContent = `⚠ ${this._t(
			"Duplicate element IDs: {ids}. Editing may produce unexpected results.",
			{ ids: duplicateIds.join(", ") },
		)}`
	}

	/**
	 * Draws `defs` and fires `diagram:load` with `warnings`: what a freshly
	 * loaded document lacked in diagram interchange, none for an edit.
	 */
	private _renderDefs(defs: BpmnDefinitions, warnings: ImportWarnings = NO_WARNINGS): void {
		// An undo or a load during a drag replaces the edge elements and what the drag holds.
		this._dragSet = null
		this._carriedEdgeSet = null
		this._containersG.innerHTML = ""
		this._edgesG.innerHTML = ""
		this._shapesG.innerHTML = ""
		this._labelsG.innerHTML = ""
		const result = render(
			defs,
			this._containersG,
			this._edgesG,
			this._shapesG,
			this._labelsG,
			this._markerId,
			this._id,
			// The plane the edits land on (see withPrimaryFirst), which a modeler
			// file does not always list first.
			primaryPlane(defs),
		)
		this._shapes = result.shapes
		this._edges = result.edges
		this._defs = defs
		this._shapeById.clear()
		for (const shape of this._shapes) this._shapeById.set(shape.id, shape)
		this._edgeById.clear()
		for (const edge of this._edges) this._edgeById.set(edge.id, edge)
		this._flowById.clear()
		for (const flow of primaryProcess(defs)?.sequenceFlows ?? []) this._flowById.set(flow.id, flow)
		this._spacingIndex = null
		this._swimlanes = swimlaneIds(defs)
		this._locked = lockedIds(defs)
		this._unmovable = unmovableIds(defs)
		this._resizableSwimlanes = resizableSwimlanes(defs)

		// Add transparent hit-area polylines for edge clicking
		for (const edge of this._edges) {
			const waypoints = edge.edge.waypoints
			if (waypoints.length < 2) continue
			const points = waypoints.map((wp) => `${wp.x},${wp.y}`).join(" ")
			const hitArea = document.createElementNS(NS, "polyline") as SVGPolylineElement
			hitArea.setAttribute("class", "bpmnkit-edge-hitarea")
			hitArea.setAttribute("data-bpmnkit-edge-hit", edge.id)
			hitArea.setAttribute("points", points)
			edge.element.appendChild(hitArea)
		}

		this._keyboard.setShapes(this._shapes)
		this._overlay.setSelection(this._selectedIds, this._shapes, this._getResizableIds())

		// Restore edge selection if the edge still exists after re-render
		if (this._selectedEdgeId) {
			const edge = this._edgeById.get(this._selectedEdgeId)
			if (edge) {
				this._overlay.setEdgeEndpoints(edge.edge.waypoints, this._selectedEdgeId)
			} else {
				this._selectedEdgeId = null
				this._overlay.setEdgeEndpoints(null, "")
			}
		}

		this._emit("diagram:load", defs, warnings)
	}

	/**
	 * Performs an edit: the editor's single mutation path.
	 *
	 * Every change goes through {@link applyOp}, including the ones typed right
	 * here — see `ops.ts` for why local edits are not allowed their own shortcut.
	 * Returns the ids the op brought into being, which a caller may need for a
	 * follow-up (starting a label edit on a fresh annotation, say).
	 */
	private _executeOp(
		op: EditorOp,
		options: { label?: string; coalesceKey?: string; select?: "all" | "first" } = {},
	): string[] {
		if (this._readOnly || !this._defs) return []
		const { defs, created } = applyOp(this._defs, op)
		// applyOp hands back the same document when nothing changed: no undo step for it.
		if (defs === this._defs) return created
		// Selection is set before the render so the new element comes up selected.
		const select =
			options.select === "all" ? created : options.select === "first" ? created.slice(0, 1) : null
		if (select) this._selectedIds = select
		this._commandStack.push(defs, options.label ?? "", options.coalesceKey)
		this._renderDefs(defs)
		if (options.label) this._announce(this._t(options.label))
		this._emit("diagram:change", defs)
		this._emit("diagram:op", op, defs)
		if (select) this._emit("editor:select", select)
		return created
	}

	/** Label of the change `undo()` would revert (for HUD tooltips), or null. */
	getUndoLabel(): string | null {
		return this._commandStack.undoLabel()
	}

	/** Label of the change `redo()` would re-apply (for HUD tooltips), or null. */
	getRedoLabel(): string | null {
		return this._commandStack.redoLabel()
	}

	private _setSelection(ids: string[]): void {
		this._selectedIds = ids
		// Select all during a drag changes what it moves.
		this._resetCarriedEdges()
		this._dragSet = null
		// Clear edge selection whenever shape selection changes
		if (this._selectedEdgeId) {
			this._selectedEdgeId = null
			this._overlay.setEdgeEndpoints(null, "")
		}
		this._overlay.setSelection(ids, this._shapes, this._getResizableIds())
		this._announceSelection(ids)
		this._emit("editor:select", ids)
	}

	/** Human-readable name for an element (its label, else its type). */
	private _displayName(id: string): string {
		const el = this._shapeById.get(id)?.flowElement
		return el?.name ?? el?.type ?? id
	}

	/** Pushes `message` to the aria-live region for assistive technology. */
	private _announce(message: string): void {
		// Re-assigning identical text does not re-trigger some screen readers, so
		// clear first when the message is unchanged.
		if (this._liveRegion.textContent === message) this._liveRegion.textContent = ""
		this._liveRegion.textContent = message
	}

	private _announceSelection(ids: string[]): void {
		// A cleared selection is left unannounced — it is usually the tail of an
		// edit (delete, cut) whose own result is the meaningful announcement.
		if (ids.length === 0) return
		if (ids.length === 1 && ids[0]) {
			this._announce(this._t("{name} selected", { name: this._displayName(ids[0]) }))
		} else {
			this._announce(this._t("{count} elements selected", { count: ids.length }))
		}
	}

	private _previewTranslate(dx: number, dy: number): void {
		if (!this._isDragging) {
			this._isDragging = true
			this._overlay.setDragging(true)
			this._emit("editor:drag", true)
		}
		const alignSnap = this._computeSnap(dx, dy)
		const spacingResult = this._computeSpacingSnap(dx, dy)

		const alignAdjX = Math.abs(alignSnap.dx - dx)
		const alignAdjY = Math.abs(alignSnap.dy - dy)
		const spacingAdjX = Math.abs(spacingResult.dx - dx)
		const spacingAdjY = Math.abs(spacingResult.dy - dy)

		// Per axis: prefer spacing snap when it fires and is closer than alignment snap
		const useSpacingX = spacingAdjX > 0 && (!alignAdjX || spacingAdjX < alignAdjX)
		const useSpacingY = spacingAdjY > 0 && (!alignAdjY || spacingAdjY < alignAdjY)
		const finalDx = useSpacingX ? spacingResult.dx : alignSnap.dx
		const finalDy = useSpacingY ? spacingResult.dy : alignSnap.dy

		this._snapDelta = { dx: finalDx, dy: finalDy }
		for (const id of this._dragged()) {
			const shape = this._shapeById.get(id)
			if (!shape) continue
			const { x, y } = shape.shape.bounds
			shape.element.setAttribute("transform", `translate(${x + finalDx} ${y + finalDy})`)
		}
		for (const edge of this._carriedEdges()) {
			edge.element.setAttribute("transform", `translate(${finalDx} ${finalDy})`)
		}
		this._overlay.setAlignmentGuides(this._computeAlignGuides(finalDx, finalDy))
		this._overlay.setDistanceGuides(
			spacingResult.guides.filter((g) => {
				const isH = g.y1 === g.y2
				return isH ? useSpacingX : useSpacingY
			}),
		)
		this._setEdgeDropHighlight(this._findEdgeDropTarget(finalDx, finalDy))
	}

	/**
	 * What a move of the selection moves, so the drag preview moves it too: the
	 * selection without what the op leaves in place (a lane, a partner's node),
	 * and what the own pool takes along (`poolHolds`).
	 */
	private _dragged(): Set<string> {
		if (this._dragSet) return this._dragSet
		const ids = this._selectedIds.filter((id) => !this._unmovable.has(id))
		const defs = this._defs
		const dragged = new Set([...ids, ...(defs ? ids.flatMap((id) => poolHolds(defs, id)) : [])])
		// Asked several times per pointer move; a new selection or render clears it.
		if (this._isDragging) this._dragSet = dragged
		return dragged
	}

	/**
	 * The edges a pool drag carries whole, as the move op translates them with
	 * their bends: a sequence flow with both ends held by a dragged pool
	 * (`poolHolds`), an association with both ends dragged. Message flows are
	 * re-docked on drop, other edges re-routed. Empty for a drag that carries no
	 * pool content.
	 */
	private _carriedEdges(): RenderedEdge[] {
		if (this._carriedEdgeSet) return this._carriedEdgeSet
		const defs = this._defs
		const dragged = this._dragged()
		const held = new Set(defs ? this._selectedIds.flatMap((id) => poolHolds(defs, id)) : [])
		const ends = held.size > 0 && defs ? edgeEnds(defs) : new Map()
		const messages = new Set(defs?.collaborations.flatMap((c) => c.messageFlows.map((f) => f.id)))
		const associations = new Set(
			defs
				? [
						...dataAssociationEnds(defs).keys(),
						...[...defs.processes, ...defs.collaborations].flatMap((c) =>
							c.associations.map((a) => a.id),
						),
					]
				: [],
		)
		const carried = this._edges.filter((edge) => {
			const flow = ends.get(edge.id)
			if (flow === undefined || messages.has(edge.id)) return false
			const within = associations.has(edge.id) ? dragged : held
			return within.has(flow[0]) && within.has(flow[1])
		})
		if (this._isDragging) this._carriedEdgeSet = carried
		return carried
	}

	/** Takes the preview's translation off the carried edges; the op or a re-render draws them. */
	private _resetCarriedEdges(): void {
		for (const edge of this._carriedEdgeSet ?? []) edge.element.removeAttribute("transform")
		this._carriedEdgeSet = null
	}

	private _cancelTranslate(): void {
		this._resetCarriedEdges()
		this._snapDelta = null
		this._overlay.setAlignmentGuides([])
		this._overlay.setDistanceGuides([])
		this._setEdgeDropHighlight(null)
		for (const id of this._dragged()) {
			const shape = this._shapeById.get(id)
			if (!shape) continue
			const { x, y } = shape.shape.bounds
			shape.element.setAttribute("transform", `translate(${x} ${y})`)
		}
		if (this._isDragging) {
			this._isDragging = false
			this._overlay.setDragging(false)
			this._overlay.setSelection(this._selectedIds, this._shapes, this._getResizableIds())
			this._emit("editor:drag", false)
		}
		this._dragSet = null
	}

	private _commitTranslate(dx: number, dy: number): void {
		this._resetCarriedEdges()
		const snap = this._snapDelta ?? { dx, dy }
		this._snapDelta = null
		this._overlay.setAlignmentGuides([])
		this._overlay.setDistanceGuides([])
		const edgeDropId = this._edgeDropTarget
		this._setEdgeDropHighlight(null)
		const moves = this._selectedIds.map((id) => ({ id, dx: snap.dx, dy: snap.dy }))
		const shapeId = this._selectedIds.length === 1 ? this._selectedIds[0] : undefined
		const before = this._defs
		if (edgeDropId && shapeId) {
			this._executeOp(
				{ kind: "move", moves, onEdge: { edgeId: edgeDropId, shapeId } },
				{ label: "Insert on flow" },
			)
		} else {
			this._executeOp({ kind: "move", moves }, { label: "Move" })
		}
		// A refused move renders nothing, so the preview would stay where it was dropped.
		if (this._defs === before) this._cancelTranslate()
		if (this._isDragging) {
			this._isDragging = false
			this._overlay.setDragging(false)
			this._emit("editor:drag", false)
		}
		this._dragSet = null
	}

	/** The `space` op a space drag from `origin` to `current` along `axis` makes; null for no room. */
	private _spaceOp(
		origin: DiagPoint,
		current: DiagPoint,
		axis: "h" | "v" | null,
	): Extract<EditorOp, { kind: "space" }> | null {
		if (!axis) return null
		const delta = axis === "h" ? current.x - origin.x : current.y - origin.y
		if (delta === 0) return null
		return { kind: "space", origin: axis === "h" ? origin.x : origin.y, axis, delta }
	}

	/** The space-tool position waiting for the next frame, and that frame's id. */
	private _spaceFrame: { id: number; args: SpacePreviewArgs } | null = null

	/**
	 * Draws the space-tool preview on the next frame, for the latest position
	 * only: a pointer reports moves faster than a screen shows them, and each
	 * preview runs the whole op on a copy of the diagram.
	 */
	private _queueSpacePreview(...args: SpacePreviewArgs): void {
		if (this._spaceFrame) {
			this._spaceFrame.args = args
			return
		}
		const frame = { id: 0, args }
		frame.id = requestAnimationFrame(() => {
			this._spaceFrame = null
			this._previewSpace(...frame.args)
		})
		this._spaceFrame = frame
	}

	/** Drops a preview still waiting for its frame, so it cannot draw after a commit or cancel. */
	private _dropSpaceFrame(): void {
		if (!this._spaceFrame) return
		cancelAnimationFrame(this._spaceFrame.id)
		this._spaceFrame = null
	}

	/** Puts every shape back where the document draws it, after a preview moved some. */
	private _resetShapes(): void {
		for (const shape of this._shapes) {
			const { x, y } = shape.shape.bounds
			shape.element.setAttribute("transform", `translate(${x} ${y})`)
		}
	}

	/**
	 * Shows what the space op would do: the shapes it moves, moved, and outlines
	 * of the pools, lanes and sub-processes it stretches. The op itself works it
	 * out, so the preview cannot disagree with the drop; a refused space shows
	 * the line only.
	 */
	private _previewSpace(origin: DiagPoint, current: DiagPoint, axis: "h" | "v" | null): void {
		this._resetShapes()
		const op = this._spaceOp(origin, current, axis)
		if (!axis || !op || !this._defs) {
			this._overlay.setSpacePreview(axis, axis === "h" ? origin.x : origin.y)
			return
		}
		// The op itself, on a copy, so the preview cannot disagree with the drop;
		// _queueSpacePreview keeps it to one run per frame.
		const spaced = applyOp(this._defs, op).defs
		const after = new Map(
			(primaryPlane(spaced)?.shapes ?? []).map((s) => [s.bpmnElement, s.bounds] as const),
		)
		const stretched: BpmnBounds[] = []
		for (const shape of this._shapes) {
			const b = shape.shape.bounds
			const next = after.get(shape.id)
			if (!next) continue
			if (next.width !== b.width || next.height !== b.height) stretched.push(next)
			else if (next.x !== b.x || next.y !== b.y) {
				shape.element.setAttribute("transform", `translate(${next.x} ${next.y})`)
			}
		}
		this._overlay.setSpacePreview(axis, op.origin, stretched)
	}

	private _commitSpace(origin: DiagPoint, current: DiagPoint, axis: "h" | "v" | null): void {
		this._dropSpaceFrame()
		this._resetShapes()
		this._overlay.setSpacePreview(null)
		const op = this._spaceOp(origin, current, axis)
		if (op) this._executeOp(op, { label: "Space tool" })
	}

	private _cancelSpace(): void {
		this._dropSpaceFrame()
		this._resetShapes()
		this._overlay.setSpacePreview(null)
	}

	private _doCreate(type: CreateShapeType, diagPoint: DiagPoint): void {
		// Read edge drop target BEFORE clearing it — _setCreateEdgeDropHighlight(null) zeroes it out.
		const pendingEdgeDrop = this._createEdgeDropTarget
		this._overlay.setGhostCreate(null)
		this._overlay.setAlignmentGuides([])
		const actualCenter = this._ghostSnapCenter ?? diagPoint
		this._ghostSnapCenter = null
		this._setCreateEdgeDropHighlight(null)
		if (!this._defs) return
		const bounds = defaultBounds(type, actualCenter.x, actualCenter.y)

		if (type === "textAnnotation") {
			const [id] = this._executeOp(
				{ kind: "createAnnotation", bounds, seed: newIdSeed() },
				{ select: "first" },
			)
			if (id) this._startLabelEdit(id)
			return
		}

		// If hovering over an activity, create a boundary event
		const boundaryHostId = this._boundaryHostId
		this._setBoundaryHost(null)

		if (boundaryHostId && isIntermediateEventType(type) && this._defs) {
			const hostShape = this._shapeById.get(boundaryHostId)
			if (hostShape) {
				const hostBounds = hostShape.shape.bounds
				// Snap the event center to the nearest point on the host boundary
				const eventBounds = snapToBoundary(actualCenter, hostBounds, 18)
				// Map palette type to event definition type
				const eventDefType = intermediateEventDefType(type)
				this._executeOp(
					{
						kind: "createBoundaryEvent",
						hostId: boundaryHostId,
						eventDefType,
						bounds: eventBounds,
						seed: newIdSeed(),
					},
					{ select: "first" },
				)
				return
			}
		}

		this._executeOp(
			{
				kind: "createShape",
				type,
				bounds,
				onEdge: pendingEdgeDrop ?? undefined,
				seed: newIdSeed(),
			},
			{ select: "first" },
		)
	}

	/**
	 * The pool tool's click: a pool where its ghost showed it (`newPoolBounds`),
	 * then its name editor, as a new annotation gets one. Refused over the own
	 * pool, and where no ghost shows (`newPoolBounds`), with no undo step.
	 */
	private _doCreatePool(diagPoint: DiagPoint): void {
		this._overlay.setGhostCreate(null)
		const bounds = this._defs && newPoolBounds(this._defs, diagPoint)
		if (!bounds) return
		const [id] = this._executeOp(
			{ kind: "addParticipant", bounds, seed: newIdSeed() },
			{ label: "Add pool", select: "first" },
		)
		if (id) this._startLabelEdit(id)
	}

	private _doConnect(srcId: string, tgtId: string): void {
		const srcShape = this._shapeById.get(srcId)
		const tgtShape = this._shapeById.get(tgtId)
		if (!srcShape || !tgtShape || this._isConnectionRefused(srcId, tgtId)) return
		// A message flow routes itself (createConnection); these waypoints serve a sequence flow.
		const obstacles = this._obstacleBounds([srcId, tgtId])
		const waypoints = computeWaypointsAvoiding(
			srcShape.shape.bounds,
			tgtShape.shape.bounds,
			obstacles,
		)
		this._executeOp(
			{ kind: "createConnection", sourceId: srcId, targetId: tgtId, waypoints, seed: newIdSeed() },
			{ label: "Connect" },
		)
	}

	/**
	 * Copies the selection; whether anything was copied. A selection of only
	 * pools, lanes, notes or a partner's nodes copies nothing, and keeps what was
	 * copied before.
	 */
	private _doCopy(): boolean {
		if (!this._defs || this._selectedIds.length === 0) return false
		const clipboard = copyElements(primaryFirst(this._defs), this._selectedIds)
		if (clipboard.elements.length === 0) return false
		this._clipboard = clipboard
		return true
	}

	private _doPaste(): void {
		if (!this._clipboard) return
		this._executeOp(
			{ kind: "paste", clipboard: this._clipboard, offsetX: 20, offsetY: 20, seed: newIdSeed() },
			{ label: "Paste", select: "all" },
		)
	}

	private _doCut(): void {
		if (!this._defs || this._selectedIds.length === 0) return
		// Paste brings back only what the clipboard holds, which has no pools,
		// lanes or other processes' nodes: a cut leaves them, as deleting them
		// (a black box with its messages) could not be pasted back. A cut whose
		// clipboard would be empty (annotations only) still deletes, but keeps
		// what was copied before.
		const left = new Set([...swimlaneIds(this._defs), ...lockedIds(this._defs)])
		const ids = this._selectedIds.filter((id) => !left.has(id))
		if (ids.length === 0) return
		const clipboard = copyElements(primaryFirst(this._defs), ids)
		if (clipboard.elements.length > 0) this._clipboard = clipboard
		this._executeOp({ kind: "delete", ids }, { label: "Cut" })
		this._setSelection([])
	}

	private _startLabelEdit(id: string): void {
		if (this._readOnly || !id) return
		const shape = this._shapeById.get(id)
		if (!shape) {
			this._startEdgeLabelEdit(id)
			return
		}
		const defs = this._defs
		if (!defs) return
		// Edit in the font the canvas draws the label in (its DI label style).
		const font = resolveLabelFont(shape.shape.label, collectLabelStyles(defs))
		const b = shape.shape.bounds
		// A pool's or lane's name sits in its header strip, not in the middle of the band.
		const anchor = !this._swimlanes.has(id)
			? b
			: shape.shape.isHorizontal === false
				? { ...b, height: POOL_HEADER }
				: { ...b, width: POOL_HEADER }
		this._labelEditor.start(
			id,
			nameOf(defs, id) ?? "",
			anchor,
			this._viewport.state,
			this._svg.getBoundingClientRect(),
			font ? labelFontCss(font, LABEL_FONT_FAMILY, LABEL_FONT_SIZE) : undefined,
		)
	}

	/**
	 * Label editing on a message flow, over its label or where `updateLabel`
	 * puts one. Sequence flows have none on the canvas yet.
	 */
	private _startEdgeLabelEdit(id: string): void {
		const edge = this._edgeById.get(id)?.edge
		const defs = this._defs
		if (!edge || !defs || this.getElementType(id) !== "messageFlow") return
		const anchor = edge.label?.bounds ?? edgeLabelBounds(edge.waypoints, nameOf(defs, id))
		if (!anchor) return
		const font = resolveLabelFont(edge.label, collectLabelStyles(defs))
		this._labelEditor.start(
			id,
			nameOf(defs, id) ?? "",
			anchor,
			this._viewport.state,
			this._svg.getBoundingClientRect(),
			font ? labelFontCss(font, LABEL_FONT_FAMILY, LABEL_FONT_SIZE) : undefined,
		)
	}

	private _connectSourceBounds(): { x: number; y: number; width: number; height: number } | null {
		const sourceId = this._connectSourceId()
		if (!sourceId) return null
		const shape = this._shapeById.get(sourceId)
		return shape ? shape.shape.bounds : null
	}

	private _connectSourceId(): string | null {
		const mode = this._stateMachine.mode
		if (mode.mode !== "select") return null
		const sub = mode.sub
		return sub.name === "connecting" || sub.name === "pointing-port" ? sub.sourceId : null
	}

	/** True when hovering a target the connect tool would reject (self, or a rule violation). */
	private _isConnectTargetInvalid(targetId: string | null): boolean {
		if (!targetId) return false
		const sourceId = this._connectSourceId()
		if (!sourceId) return false
		return targetId === sourceId || this._isConnectionRefused(sourceId, targetId)
	}

	/**
	 * Whether connecting `sourceId` to `targetId` would add nothing: neither a
	 * message flow nor a sequence flow may join them (`connectionKind`, which
	 * also judges a locked source), or `canConnect` forbids the sequence flow.
	 */
	private _isConnectionRefused(sourceId: string, targetId: string): boolean {
		const kind = this._defs ? connectionKind(this._defs, sourceId, targetId) : undefined
		if (kind !== "sequence") return kind === undefined
		const srcType = this._shapeById.get(sourceId)?.flowElement?.type
		const tgtType = this._shapeById.get(targetId)?.flowElement?.type
		return srcType !== undefined && tgtType !== undefined && !canConnect(srcType, tgtType)
	}

	/** Whether a boundary event may attach to `id`: an activity of the primary process. */
	private _canHostBoundary(id: string): boolean {
		const type = this._shapeById.get(id)?.flowElement?.type
		return type !== undefined && canAttach(type) && this._canEndFlow(id)
	}

	/** Whether a sequence flow may start or end at `id`: not at a pool, a lane or another process's node. */
	private _canEndFlow(id: string): boolean {
		return !this._swimlanes.has(id) && !this._locked.has(id)
	}

	/** Bounds of every shape a route must go around: all but pools, lanes and `except`. */
	private _obstacleBounds(except: readonly string[]): BpmnBounds[] {
		return this._shapes
			.filter((s) => !this._swimlanes.has(s.id) && !except.includes(s.id))
			.map((s) => s.shape.bounds)
	}

	// ── New public helpers ─────────────────────────────────────────────

	/** Returns screen-space bounds of a shape (for positioning overlays). */
	getShapeBounds(id: string): { x: number; y: number; width: number; height: number } | null {
		const shape = this._shapeById.get(id)
		if (!shape) return null
		const b = shape.shape.bounds
		const vp = this._viewport.state
		const svgRect = this._svg.getBoundingClientRect()
		const { x, y } = diagramToScreen(b.x, b.y, vp, svgRect)
		return { x, y, width: b.width * vp.scale, height: b.height * vp.scale }
	}

	/**
	 * Returns the BPMN element type for a given id, or null if not found:
	 * "participant" for a pool, "lane" for a lane and, for an edge,
	 * "messageFlow" or "sequenceFlow".
	 */
	getElementType(id: string): string | null {
		const shape = this._shapeById.get(id)
		if (!shape) {
			if (!this._edgeById.has(id)) return null
			const isMessage = this._defs?.collaborations.some((c) =>
				c.messageFlows.some((m) => m.id === id),
			)
			return isMessage ? "messageFlow" : "sequenceFlow"
		}
		if (shape.annotation !== undefined) return "textAnnotation"
		if (this._swimlanes.has(id)) {
			return this._defs?.collaborations.some((c) => c.participants.some((p) => p.id === id))
				? "participant"
				: "lane"
		}
		const bpmnType = shape.flowElement?.type ?? null
		if (!bpmnType) return null
		// For events, resolve to specific palette type based on event definition
		const el = shape.flowElement
		if (
			el &&
			(el.type === "startEvent" ||
				el.type === "endEvent" ||
				el.type === "intermediateCatchEvent" ||
				el.type === "intermediateThrowEvent")
		) {
			const def = el.eventDefinitions[0]
			if (def) {
				return resolveEventPaletteType(el.type, def.type)
			}
		}
		return bpmnType
	}

	/**
	 * Creates a new element of the given type connected to the source shape,
	 * using smart placement (right → bottom → top, avoids overlaps).
	 * Returns the new element's id.
	 */
	addConnectedElement(sourceId: string, type: CreateShapeType, name?: string): string | null {
		if (!this._defs) return null
		const srcShape = this._shapeById.get(sourceId)
		if (!srcShape) return null
		const srcBounds = srcShape.shape.bounds

		let w = 100
		let h = 80
		if (type === "startEvent" || type === "endEvent") {
			w = 36
			h = 36
		} else if (
			type === "exclusiveGateway" ||
			type === "parallelGateway" ||
			type === "inclusiveGateway" ||
			type === "eventBasedGateway"
		) {
			w = 50
			h = 50
		}

		const newBounds = this._smartPlaceBounds(srcBounds, sourceId, w, h)
		const obstacles = this._obstacleBounds([sourceId])
		const waypoints = computeWaypointsAvoiding(srcBounds, newBounds, obstacles)
		const [id] = this._executeOp(
			{
				kind: "createConnected",
				sourceId,
				type,
				name,
				bounds: newBounds,
				waypoints,
				seed: newIdSeed(),
			},
			{ select: "first" },
		)
		return id ?? null
	}

	private _smartPlaceBounds(
		srcBounds: BpmnBounds,
		sourceId: string,
		w: number,
		h: number,
	): BpmnBounds {
		const GAP = 60
		const srcCx = srcBounds.x + srcBounds.width / 2
		const srcCy = srcBounds.y + srcBounds.height / 2

		// Find directions already occupied by outgoing connections
		const takenDirs = new Set<string>()
		const process = this._defs ? primaryProcess(this._defs) : undefined
		if (process) {
			for (const flow of process.sequenceFlows) {
				if (flow.sourceRef !== sourceId) continue
				const tgt = this._shapeById.get(flow.targetRef)
				if (!tgt) continue
				const tCx = tgt.shape.bounds.x + tgt.shape.bounds.width / 2
				const tCy = tgt.shape.bounds.y + tgt.shape.bounds.height / 2
				const ddx = tCx - srcCx
				const ddy = tCy - srcCy
				const dir =
					Math.abs(ddx) >= Math.abs(ddy)
						? ddx >= 0
							? "right"
							: "left"
						: ddy >= 0
							? "bottom"
							: "top"
				takenDirs.add(dir)
			}
		}

		// Try primary candidates: right → bottom → top
		const candidates: Array<{ dir: string; bounds: BpmnBounds }> = [
			{
				dir: "right",
				bounds: { x: srcBounds.x + srcBounds.width + GAP, y: srcCy - h / 2, width: w, height: h },
			},
			{
				dir: "bottom",
				bounds: {
					x: srcCx - w / 2,
					y: srcBounds.y + srcBounds.height + GAP,
					width: w,
					height: h,
				},
			},
			{
				dir: "top",
				bounds: { x: srcCx - w / 2, y: srcBounds.y - GAP - h, width: w, height: h },
			},
		]

		for (const { dir, bounds } of candidates) {
			if (!takenDirs.has(dir) && !this._overlapsAny(bounds)) return bounds
		}

		// All primary positions blocked — increase gap for bottom/top
		for (let extra = GAP * 2; extra <= GAP * 6; extra += GAP) {
			const bot: BpmnBounds = {
				x: srcCx - w / 2,
				y: srcBounds.y + srcBounds.height + extra,
				width: w,
				height: h,
			}
			if (!this._overlapsAny(bot)) return bot
			const top: BpmnBounds = {
				x: srcCx - w / 2,
				y: srcBounds.y - extra - h,
				width: w,
				height: h,
			}
			if (!this._overlapsAny(top)) return top
		}

		// Absolute fallback
		return { x: srcBounds.x + srcBounds.width + GAP * 5, y: srcCy - h / 2, width: w, height: h }
	}

	private _overlapsAny(bounds: BpmnBounds): boolean {
		const MARGIN = 10
		for (const shape of this._shapes) {
			// A new node goes inside a pool; overlapping its band is the point.
			if (this._swimlanes.has(shape.id)) continue
			const b = shape.shape.bounds
			if (
				bounds.x < b.x + b.width + MARGIN &&
				bounds.x + bounds.width + MARGIN > b.x &&
				bounds.y < b.y + b.height + MARGIN &&
				bounds.y + bounds.height + MARGIN > b.y
			) {
				return true
			}
		}
		return false
	}

	/**
	 * Sets the external label position for an event or gateway shape.
	 */
	setLabelPosition(shapeId: string, position: LabelPosition): void {
		const shape = this._shapeById.get(shapeId)
		if (!shape) return
		const labelBounds = labelBoundsForPosition(shape.shape.bounds, position)
		this._executeOp(
			{ kind: "labelPosition", id: shapeId, bounds: labelBounds },
			{ label: "Move label" },
		)
	}

	/** Starts inline label editing for the element with the given id. */
	editLabel(id: string): void {
		this._startLabelEdit(id)
	}

	/** Copies then pastes the current selection with a small offset. */
	duplicate(): void {
		// Nothing copied would paste the clipboard from before.
		if (this._doCopy()) this._doPaste()
	}

	/**
	 * Enters connection-drawing mode with the given shape as source.
	 * The user then moves the mouse and clicks a target shape to complete the connection.
	 */
	startConnectionFrom(sourceId: string): void {
		const shape = this._shapeById.get(sourceId)
		if (!shape) return
		this._viewport.lock(true)
		this._stateMachine.setMode({
			mode: "select",
			sub: { name: "connecting", sourceId, ghostEnd: { x: 0, y: 0 } },
		})
	}

	/**
	 * Adds an unnamed lane `where` `refId`, the own pool or one of its top-level
	 * lanes, and selects it; the first on a pool without lanes makes two, as
	 * bpmn-js does, so the old content has a lane of its own. Returns the new lane's id, or null when refused (nested
	 * lanes, other pools), which adds no undo step.
	 */
	addLane(refId: string, where: "above" | "below"): string | null {
		if (!this._defs || !canAddLane(this._defs, refId)) return null
		const [id] = this._executeOp(
			{ kind: "addLane", refId, where, seed: newIdSeed() },
			{ label: "Add lane", select: "first" },
		)
		return id ?? null
	}

	/**
	 * Divides the own pool `poolId`, which has no lanes, into `count` sibling
	 * lanes (dividing a lane would make child lanes, which the editor does not
	 * edit): one `addLane` op with `count`, which splits the
	 * pool's height when it is tall enough and grows it otherwise, so a relay
	 * replays it as it is, in one undo step. Does nothing on a pool that has
	 * lanes or is not the own.
	 */
	divideLanes(poolId: string, count: 2 | 3): void {
		if (!this._defs || !canDivideLanes(this._defs, poolId)) return
		const label = count === 2 ? "Divide into two lanes" : "Divide into three lanes"
		this._executeOp(
			{ kind: "addLane", refId: poolId, where: "below", count, seed: newIdSeed() },
			{ label },
		)
	}

	/** Creates a text annotation linked to the given source shape via an association. */
	createAnnotationFor(sourceId: string): void {
		if (!this._defs) return
		const srcShape = this._shapeById.get(sourceId)
		if (!srcShape) return
		const srcBounds = srcShape.shape.bounds

		// Place annotation above-right of source
		const annW = 100
		const annH = 50
		const annBounds = {
			x: srcBounds.x + srcBounds.width + 30,
			y: srcBounds.y - annH - 10,
			width: annW,
			height: annH,
		}

		const [id] = this._executeOp(
			{
				kind: "createAnnotationFor",
				sourceId,
				bounds: annBounds,
				sourceBounds: srcBounds,
				seed: newIdSeed(),
			},
			{ select: "first" },
		)
		if (id) this._startLabelEdit(id)
	}

	/** Updates the color of a shape in the diagram. Pass `{}` to clear colors. */
	updateColor(id: string, color: DiColor): void {
		this._executeOp(
			{ kind: "color", id, color },
			{ label: "Change colour", coalesceKey: `color:${id}` },
		)
	}

	// ── Private helpers ────────────────────────────────────────────────

	private _setEdgeSelected(edgeId: string | null): void {
		// Clear shape selection when edge is selected
		if (edgeId && this._selectedIds.length > 0) {
			this._selectedIds = []
			this._overlay.setSelection([], this._shapes)
		}
		this._selectedEdgeId = edgeId
		if (edgeId) {
			const edge = this._edgeById.get(edgeId)
			this._overlay.setEdgeEndpoints(edge?.edge.waypoints ?? null, edgeId)
			this._emit("editor:select", [edgeId])
		} else {
			this._overlay.setEdgeEndpoints(null, "")
			this._emit("editor:select", [])
		}
	}

	/** Changes a flow element's type (e.g. exclusiveGateway → parallelGateway). */
	changeElementType(id: string, newType: CreateShapeType): void {
		const current = this._shapeById.get(id)?.flowElement?.type
		if (current && !canMorph(current, newType)) return
		this._executeOp({ kind: "changeType", id, type: newType }, { label: "Change type" })
	}

	private _findEdgeDropTarget(dx: number, dy: number): string | null {
		if (this._selectedIds.length !== 1) return null
		const id = this._selectedIds[0]
		// insertShapeOnEdge refuses these, so no split is offered for them.
		if (!id || !this._defs || !this._canEndFlow(id)) return null
		const shape = this._shapeById.get(id)
		if (!shape) return null

		const b = shape.shape.bounds
		const cx = b.x + dx + b.width / 2
		const cy = b.y + dy + b.height / 2

		const process = primaryProcess(this._defs)
		if (!process) return null

		const TOLERANCE = 20

		for (const edge of this._edges) {
			const flow = this._flowById.get(edge.id)
			if (!flow) continue
			// Skip edges that are already connected to the shape being moved
			if (flow.sourceRef === id || flow.targetRef === id) continue

			const wps = edge.edge.waypoints
			for (let i = 0; i < wps.length - 1; i++) {
				const a = wps[i]
				const b2 = wps[i + 1]
				if (!a || !b2) continue

				const minX = Math.min(a.x, b2.x) - TOLERANCE
				const maxX = Math.max(a.x, b2.x) + TOLERANCE
				const minY = Math.min(a.y, b2.y) - TOLERANCE
				const maxY = Math.max(a.y, b2.y) + TOLERANCE

				if (cx >= minX && cx <= maxX && cy >= minY && cy <= maxY) {
					return edge.id
				}
			}
		}
		return null
	}

	private _setEdgeDropHighlight(edgeId: string | null): void {
		if (this._edgeDropTarget) {
			const prev = this._edgeById.get(this._edgeDropTarget)
			prev?.element.classList.remove("bpmnkit-edge-split-highlight")
		}
		this._edgeDropTarget = edgeId
		if (edgeId) {
			const edge = this._edgeById.get(edgeId)
			edge?.element.classList.add("bpmnkit-edge-split-highlight")
		}
	}

	private _previewEndpointMove(edgeId: string, isStart: boolean, diagPoint: DiagPoint): void {
		if (!this._defs) return
		const edge = this._edgeById.get(edgeId)
		if (!edge) return
		const flow = primaryProcess(this._defs)?.sequenceFlows.find((sf) => sf.id === edgeId)
		if (!flow) return
		const plane = primaryPlane(this._defs)
		if (!plane) return
		const srcDi = plane.shapes.find((s) => s.bpmnElement === flow.sourceRef)
		const tgtDi = plane.shapes.find((s) => s.bpmnElement === flow.targetRef)
		if (!srcDi || !tgtDi) return
		const waypoints = edge.edge.waypoints
		let srcPort: PortDir
		let tgtPort: PortDir
		if (isStart) {
			srcPort = closestPort(diagPoint, srcDi.bounds)
			const lastWp = waypoints[waypoints.length - 1]
			tgtPort = lastWp ? portFromWaypoint(lastWp, tgtDi.bounds) : "left"
		} else {
			const firstWp = waypoints[0]
			srcPort = firstWp ? portFromWaypoint(firstWp, srcDi.bounds) : "right"
			tgtPort = closestPort(diagPoint, tgtDi.bounds)
		}
		const newWaypoints = computeWaypointsWithPorts(srcDi.bounds, srcPort, tgtDi.bounds, tgtPort)
		this._overlay.setEndpointDragGhost(newWaypoints)
	}

	private _commitEndpointMove(edgeId: string, isStart: boolean, diagPoint: DiagPoint): void {
		if (!this._defs) return
		this._overlay.setEndpointDragGhost(null)
		const edge = this._edgeById.get(edgeId)
		if (!edge) return
		const flow = primaryProcess(this._defs)?.sequenceFlows.find((sf) => sf.id === edgeId)
		if (!flow) return
		const plane = primaryPlane(this._defs)
		if (!plane) return
		const srcDi = plane.shapes.find((s) => s.bpmnElement === flow.sourceRef)
		const tgtDi = plane.shapes.find((s) => s.bpmnElement === flow.targetRef)
		if (!srcDi || !tgtDi) return
		const newPort = isStart
			? closestPort(diagPoint, srcDi.bounds)
			: closestPort(diagPoint, tgtDi.bounds)
		this._executeOp({ kind: "reconnect", edgeId, isStart, port: newPort }, { label: "Reconnect" })
	}

	/**
	 * Whether `id` gets resize handles: an annotation, a resizable node of the
	 * primary process, or a pool or lane a resize may change. Pools and lanes
	 * have no `flowElement`, so they are asked by id.
	 */
	private _isResizable(id: string): boolean {
		const shape = this._shapeById.get(id)
		if (!shape) return false
		if (shape.annotation !== undefined) return true
		if (this._swimlanes.has(id)) return this._resizableSwimlanes.has(id)
		return (
			shape.flowElement !== undefined && canResize(shape.flowElement.type) && !this._locked.has(id)
		)
	}

	private _getResizableIds(): Set<string> {
		return new Set(this._shapes.map((shape) => shape.id).filter((id) => this._isResizable(id)))
	}

	/** The bounds a resize of `id` to `bounds` will give it: a pool or lane stops where its limits do. */
	private _resizePreview(id: string, bounds: BpmnBounds): BpmnBounds {
		if (!this._defs || !this._resizableSwimlanes.has(id)) return bounds
		return swimlaneResizeBounds(this._defs, id, bounds) ?? bounds
	}

	// ── Snap / alignment guides ───────────────────────────────────────

	/**
	 * What a drag snaps and what it snaps to: the selected shapes it moves, and
	 * every shape it neither moves nor holds. The content a pool carries along
	 * is neither, so its old positions are not a target for its own pool.
	 */
	private _snapShapes(): { movingShapes: RenderedShape[]; staticShapes: RenderedShape[] } {
		const dragged = this._dragged()
		const selected = new Set(this._selectedIds)
		return {
			movingShapes: this._shapes.filter((s) => selected.has(s.id) && dragged.has(s.id)),
			staticShapes: this._shapes.filter((s) => !selected.has(s.id) && !dragged.has(s.id)),
		}
	}

	private _computeSnap(dx: number, dy: number): { dx: number; dy: number } {
		const { movingShapes, staticShapes } = this._snapShapes()
		if (movingShapes.length === 0) return { dx, dy }

		const scale = this._viewport.state.scale
		const threshold = 8 / scale

		const movingXVals: number[] = []
		const movingYVals: number[] = []
		for (const s of movingShapes) {
			const b = s.shape.bounds
			movingXVals.push(b.x + dx, b.x + dx + b.width / 2, b.x + dx + b.width)
			movingYVals.push(b.y + dy, b.y + dy + b.height / 2, b.y + dy + b.height)
		}

		const staticXVals: number[] = []
		const staticYVals: number[] = []
		for (const s of staticShapes) {
			const b = s.shape.bounds
			staticXVals.push(b.x, b.x + b.width / 2, b.x + b.width)
			staticYVals.push(b.y, b.y + b.height / 2, b.y + b.height)
		}
		// Include original positions of moving shapes as virtual snap targets
		for (const s of movingShapes) {
			const b = s.shape.bounds
			staticXVals.push(b.x, b.x + b.width / 2, b.x + b.width)
			staticYVals.push(b.y, b.y + b.height / 2, b.y + b.height)
		}

		let bestDx = dx
		let bestDy = dy
		let minDistX = threshold
		let minDistY = threshold

		for (const mx of movingXVals) {
			for (const sx of staticXVals) {
				const dist = Math.abs(mx - sx)
				if (dist < minDistX) {
					minDistX = dist
					bestDx = dx + (sx - mx)
				}
			}
		}

		for (const my of movingYVals) {
			for (const sy of staticYVals) {
				const dist = Math.abs(my - sy)
				if (dist < minDistY) {
					minDistY = dist
					bestDy = dy + (sy - my)
				}
			}
		}

		return { dx: bestDx, dy: bestDy }
	}

	private _computeAlignGuides(
		dx: number,
		dy: number,
	): Array<{ x1: number; y1: number; x2: number; y2: number }> {
		const { movingShapes, staticShapes } = this._snapShapes()
		if (movingShapes.length === 0) return []

		const guides: Array<{ x1: number; y1: number; x2: number; y2: number }> = []
		const EXT = 2000
		// Include original positions of moving shapes as virtual reference points
		const allStaticRef = [...staticShapes, ...movingShapes]

		for (const ms of movingShapes) {
			const mb = ms.shape.bounds
			const mxVals = [mb.x + dx, mb.x + dx + mb.width / 2, mb.x + dx + mb.width]
			const myVals = [mb.y + dy, mb.y + dy + mb.height / 2, mb.y + dy + mb.height]

			for (const ss of allStaticRef) {
				const sb = ss.shape.bounds
				const sxVals = [sb.x, sb.x + sb.width / 2, sb.x + sb.width]
				const syVals = [sb.y, sb.y + sb.height / 2, sb.y + sb.height]

				for (const mx of mxVals) {
					for (const sx of sxVals) {
						if (Math.abs(mx - sx) < 1) {
							guides.push({ x1: mx, y1: -EXT, x2: mx, y2: EXT })
						}
					}
				}
				for (const my of myVals) {
					for (const sy of syVals) {
						if (Math.abs(my - sy) < 1) {
							guides.push({ x1: -EXT, y1: my, x2: EXT, y2: my })
						}
					}
				}
			}
		}

		return guides
	}

	// ── Spacing snap (equal-distance guides) ──────────────────────────

	private _computeSpacingSnap(
		dx: number,
		dy: number,
	): { dx: number; dy: number; guides: Array<{ x1: number; y1: number; x2: number; y2: number }> } {
		const { movingShapes, staticShapes } = this._snapShapes()
		if (movingShapes.length !== 1 || staticShapes.length < 2) {
			return { dx, dy, guides: [] }
		}

		const movingShape = movingShapes[0]
		if (!movingShape) return { dx, dy, guides: [] }
		const moving = movingShape.shape.bounds
		const scale = this._viewport.state.scale
		const threshold = 8 / scale

		// Every candidate position derives from a pair of static shapes and is
		// independent of the pointer, so the O(S²) pair scan runs once per drag
		// and each move is a binary search over the sorted candidates.
		const index = this._spacingCandidates(staticShapes)
		const mx = moving.x + dx
		const my = moving.y + dy
		const mCy = moving.y + dy + moving.height / 2
		const mCx = moving.x + dx + moving.width / 2

		const guides: Array<{ x1: number; y1: number; x2: number; y2: number }> = []
		let bestDx = dx
		let bestDy = dy

		const bestX = nearestCandidate(
			[
				{ list: index.h0, target: mx },
				{ list: index.h1, target: mx + moving.width },
			],
			threshold,
		)
		if (bestX) {
			const { entry, target } = bestX
			bestDx = dx + (entry.value - target)
			if (entry.kind === 0) {
				guides.push(
					{ x1: entry.a, y1: mCy, x2: entry.b, y2: mCy },
					{ x1: entry.c, y1: mCy, x2: entry.value, y2: mCy },
				)
			} else {
				guides.push(
					{ x1: entry.value, y1: mCy, x2: entry.c, y2: mCy },
					{ x1: entry.a, y1: mCy, x2: entry.b, y2: mCy },
				)
			}
		}

		const bestY = nearestCandidate(
			[
				{ list: index.v0, target: my },
				{ list: index.v1, target: my + moving.height },
			],
			threshold,
		)
		if (bestY) {
			const { entry, target } = bestY
			bestDy = dy + (entry.value - target)
			if (entry.kind === 0) {
				guides.push(
					{ x1: mCx, y1: entry.a, x2: mCx, y2: entry.b },
					{ x1: mCx, y1: entry.c, x2: mCx, y2: entry.value },
				)
			} else {
				guides.push(
					{ x1: mCx, y1: entry.value, x2: mCx, y2: entry.c },
					{ x1: mCx, y1: entry.a, x2: mCx, y2: entry.b },
				)
			}
		}

		return { dx: bestDx, dy: bestDy, guides }
	}

	/**
	 * Candidate snap positions from every ordered pair (A, B) of static shapes
	 * where B lies right of / below A: the moving shape may sit right of B or
	 * left of A (below B / above A) at the same gap. Cached for the drag: it is
	 * rebuilt only when the rendered shapes or the selection change.
	 */
	private _spacingCandidates(staticShapes: RenderedShape[]): SpacingIndex {
		const key = this._selectedIds.join("\0")
		const cached = this._spacingIndex
		if (cached && cached.shapes === this._shapes && cached.key === key) return cached

		const h: SpacingEntry[] = []
		const v: SpacingEntry[] = []
		const count = staticShapes.length
		for (let ia = 0; ia < count; ia++) {
			const A = (staticShapes[ia] as RenderedShape).shape.bounds
			const aRight = A.x + A.width
			const aBottom = A.y + A.height
			for (let ib = 0; ib < count; ib++) {
				if (ia === ib) continue
				const B = (staticShapes[ib] as RenderedShape).shape.bounds
				const ord = (ia * count + ib) * 2
				const bLeft = B.x
				if (bLeft > aRight) {
					const gap = bLeft - aRight
					const bRight = B.x + B.width
					// kind 0: moving sits right of B; a→b is the reference gap, c→value the new one.
					h.push({ kind: 0, value: bRight + gap, ord, a: aRight, b: bLeft, c: bRight })
					// kind 1: moving sits left of A; value→c is the new gap, a→b the reference.
					h.push({ kind: 1, value: A.x - gap, ord: ord + 1, a: aRight, b: bLeft, c: A.x })
				}
				const bTop = B.y
				if (bTop > aBottom) {
					const gap = bTop - aBottom
					const bBottom = B.y + B.height
					v.push({ kind: 0, value: bBottom + gap, ord, a: aBottom, b: bTop, c: bBottom })
					v.push({ kind: 1, value: A.y - gap, ord: ord + 1, a: aBottom, b: bTop, c: A.y })
				}
			}
		}
		const index: SpacingIndex = {
			shapes: this._shapes,
			key,
			h0: sortCandidates(h.filter((e) => e.kind === 0)),
			h1: sortCandidates(h.filter((e) => e.kind === 1)),
			v0: sortCandidates(v.filter((e) => e.kind === 0)),
			v1: sortCandidates(v.filter((e) => e.kind === 1)),
		}
		this._spacingIndex = index
		return index
	}

	// ── Create-mode helpers ────────────────────────────────────────────

	private _computeCreateSnap(bounds: BpmnBounds): BpmnBounds {
		if (this._shapes.length === 0) return bounds
		const scale = this._viewport.state.scale
		const threshold = 8 / scale

		const bxVals = [bounds.x, bounds.x + bounds.width / 2, bounds.x + bounds.width]
		const byVals = [bounds.y, bounds.y + bounds.height / 2, bounds.y + bounds.height]

		const sxVals: number[] = []
		const syVals: number[] = []
		for (const s of this._shapes) {
			const b = s.shape.bounds
			sxVals.push(b.x, b.x + b.width / 2, b.x + b.width)
			syVals.push(b.y, b.y + b.height / 2, b.y + b.height)
		}

		let bestDx = 0
		let bestDy = 0
		let minDistX = threshold
		let minDistY = threshold

		for (const bx of bxVals) {
			for (const sx of sxVals) {
				const dist = Math.abs(bx - sx)
				if (dist < minDistX) {
					minDistX = dist
					bestDx = sx - bx
				}
			}
		}
		for (const by of byVals) {
			for (const sy of syVals) {
				const dist = Math.abs(by - sy)
				if (dist < minDistY) {
					minDistY = dist
					bestDy = sy - by
				}
			}
		}

		return { ...bounds, x: bounds.x + bestDx, y: bounds.y + bestDy }
	}

	private _computeCreateGuides(
		bounds: BpmnBounds,
	): Array<{ x1: number; y1: number; x2: number; y2: number }> {
		const guides: Array<{ x1: number; y1: number; x2: number; y2: number }> = []
		const EXT = 2000
		const bxVals = [bounds.x, bounds.x + bounds.width / 2, bounds.x + bounds.width]
		const byVals = [bounds.y, bounds.y + bounds.height / 2, bounds.y + bounds.height]

		for (const s of this._shapes) {
			const sb = s.shape.bounds
			const sxVals = [sb.x, sb.x + sb.width / 2, sb.x + sb.width]
			const syVals = [sb.y, sb.y + sb.height / 2, sb.y + sb.height]
			for (const bx of bxVals) {
				for (const sx of sxVals) {
					if (Math.abs(bx - sx) < 1) guides.push({ x1: bx, y1: -EXT, x2: bx, y2: EXT })
				}
			}
			for (const by of byVals) {
				for (const sy of syVals) {
					if (Math.abs(by - sy) < 1) guides.push({ x1: -EXT, y1: by, x2: EXT, y2: by })
				}
			}
		}

		return guides
	}

	private _findCreateEdgeDrop(bounds: BpmnBounds): string | null {
		if (!this._defs) return null
		const cx = bounds.x + bounds.width / 2
		const cy = bounds.y + bounds.height / 2
		const process = primaryProcess(this._defs)
		if (!process) return null
		const TOLERANCE = 20
		for (const edge of this._edges) {
			const flow = this._flowById.get(edge.id)
			if (!flow) continue
			const wps = edge.edge.waypoints
			for (let i = 0; i < wps.length - 1; i++) {
				const a = wps[i]
				const b = wps[i + 1]
				if (!a || !b) continue
				const minX = Math.min(a.x, b.x) - TOLERANCE
				const maxX = Math.max(a.x, b.x) + TOLERANCE
				const minY = Math.min(a.y, b.y) - TOLERANCE
				const maxY = Math.max(a.y, b.y) + TOLERANCE
				if (cx >= minX && cx <= maxX && cy >= minY && cy <= maxY) return edge.id
			}
		}
		return null
	}

	private _setBoundaryHost(shapeId: string | null): void {
		if (this._boundaryHostId === shapeId) return
		this._boundaryHostId = shapeId
		if (shapeId) {
			const shape = this._shapeById.get(shapeId)
			this._overlay.setBoundaryHostHighlight(shape ? shape.shape.bounds : null)
		} else {
			this._overlay.setBoundaryHostHighlight(null)
		}
	}

	private _setCreateEdgeDropHighlight(edgeId: string | null): void {
		if (this._createEdgeDropTarget === edgeId) return
		if (this._createEdgeDropTarget) {
			const prev = this._edgeById.get(this._createEdgeDropTarget)
			prev?.element.classList.remove("bpmnkit-edge-split-highlight")
		}
		this._createEdgeDropTarget = edgeId
		if (edgeId) {
			const edge = this._edgeById.get(edgeId)
			edge?.element.classList.add("bpmnkit-edge-split-highlight")
		}
	}

	// ── Pointer event handlers ─────────────────────────────────────────

	private readonly _onPointerDown = (e: PointerEvent): void => {
		if (e.button !== 0) return
		const rect = this._svg.getBoundingClientRect()
		const diag = screenToDiagram(e.clientX, e.clientY, this._viewport.state, rect)
		const hit = this._hitTest(e.clientX, e.clientY)
		this._stateMachine.onPointerDown(e, diag, hit)
	}

	private readonly _onPointerMove = (e: PointerEvent): void => {
		const rect = this._svg.getBoundingClientRect()
		const diag = screenToDiagram(e.clientX, e.clientY, this._viewport.state, rect)
		const hit = this._hitTest(e.clientX, e.clientY)
		this._stateMachine.onPointerMove(e, diag, hit)
		const mode = this._stateMachine.mode
		if (mode.mode === "create" && mode.elementType === "participant") {
			const bounds = (this._defs && newPoolBounds(this._defs, diag)) ?? null
			const refused = bounds !== null && this._defs !== null && poolRefused(this._defs, bounds)
			this._overlay.setGhostPool(bounds, refused)
		} else if (mode.mode === "create") {
			const rawBounds = defaultBounds(mode.elementType, diag.x, diag.y)
			const snapped = this._computeCreateSnap(rawBounds)
			const snappedCenter: DiagPoint = {
				x: snapped.x + snapped.width / 2,
				y: snapped.y + snapped.height / 2,
			}
			this._ghostSnapCenter = snappedCenter
			this._overlay.setGhostCreate(mode.elementType, snappedCenter)
			this._overlay.setAlignmentGuides(this._computeCreateGuides(snapped))
			this._setCreateEdgeDropHighlight(this._findCreateEdgeDrop(snapped))

			// Detect boundary event attachment target for intermediate event types
			if (isIntermediateEventType(mode.elementType) && hit.type === "shape") {
				if (this._canHostBoundary(hit.id)) {
					this._setBoundaryHost(hit.id)
				} else {
					this._setBoundaryHost(null)
				}
			} else {
				this._setBoundaryHost(null)
			}
		}
	}

	private readonly _onPointerUp = (e: PointerEvent): void => {
		if (e.button !== 0) return
		const rect = this._svg.getBoundingClientRect()
		const diag = screenToDiagram(e.clientX, e.clientY, this._viewport.state, rect)
		const hit = this._hitTest(e.clientX, e.clientY)
		this._stateMachine.onPointerUp(e, diag, hit)
		if (e.pointerType === "touch") this._detectDoubleTap(e, hit)
	}

	/** On coarse pointers, a double-tap on a shape starts label editing (mirrors dblclick). */
	private _detectDoubleTap(e: PointerEvent, hit: HitResult): void {
		if (hit.type !== "shape") {
			this._lastTap = null
			return
		}
		const now = Date.now()
		const prev = this._lastTap
		if (
			prev &&
			prev.id === hit.id &&
			now - prev.t < 300 &&
			Math.hypot(e.clientX - prev.x, e.clientY - prev.y) < 20
		) {
			this._lastTap = null
			this._startLabelEdit(hit.id)
		} else {
			this._lastTap = { t: now, x: e.clientX, y: e.clientY, id: hit.id }
		}
	}

	private readonly _onPointerCancel = (_e: PointerEvent): void => {
		this._stateMachine.cancel()
	}

	private readonly _onDblClick = (e: MouseEvent): void => {
		const rect = this._svg.getBoundingClientRect()
		const diag = screenToDiagram(e.clientX, e.clientY, this._viewport.state, rect)
		const hit = this._hitTest(e.clientX, e.clientY)
		this._stateMachine.onDblClick(e, diag, hit)
	}

	private readonly _onKeyDown = (e: KeyboardEvent): void => {
		// Don't intercept keys typed into form controls or editable elements
		const _kbTarget = e.target as HTMLElement
		if (
			_kbTarget.tagName === "INPUT" ||
			_kbTarget.tagName === "TEXTAREA" ||
			_kbTarget.isContentEditable
		)
			return
		if (this._readOnly) return
		this._stateMachine.onKeyDown(e)

		if (!e.ctrlKey && !e.metaKey && !e.altKey) {
			// Tool switch, as listed in the HUD shortcut help.
			const key = e.key.toLowerCase()
			if (key === "v" || key === "h") {
				e.preventDefault()
				this.setTool(key === "v" ? "select" : "pan")
			}
		}

		if (e.ctrlKey || e.metaKey) {
			// With Shift held, browsers report the upper-case letter.
			switch (e.key.toLowerCase()) {
				case "z":
					if (e.shiftKey) {
						e.preventDefault()
						this.redo()
					} else {
						e.preventDefault()
						this.undo()
					}
					break
				case "y":
					e.preventDefault()
					this.redo()
					break
				case "a":
					e.preventDefault()
					this.selectAll()
					break
				case "c":
					e.preventDefault()
					this._doCopy()
					break
				case "v":
					e.preventDefault()
					this._doPaste()
					break
				case "x":
					e.preventDefault()
					this._doCut()
					break
			}
		}
	}

	// ── Hit testing ───────────────────────────────────────────────────

	private _hitTest(clientX: number, clientY: number): HitResult {
		const el = document.elementFromPoint(clientX, clientY)
		if (!el) return { type: "canvas" }

		const handleEl = el.closest("[data-bpmnkit-handle]")
		if (handleEl) {
			const shapeId = handleEl.getAttribute("data-bpmnkit-id")
			const handle = handleEl.getAttribute("data-bpmnkit-handle") as HandleDir | null
			if (shapeId && handle) return { type: "handle", shapeId, handle }
		}

		const portEl = el.closest("[data-bpmnkit-port]")
		if (portEl) {
			const shapeId = portEl.getAttribute("data-bpmnkit-id")
			const port = portEl.getAttribute("data-bpmnkit-port") as PortDir | null
			if (shapeId && port) return { type: "port", shapeId, port }
		}

		const endpointEl = el.closest("[data-bpmnkit-endpoint]")
		if (endpointEl) {
			const edgeId = endpointEl.getAttribute("data-bpmnkit-id")
			const ep = endpointEl.getAttribute("data-bpmnkit-endpoint")
			if (edgeId && ep) return { type: "edge-endpoint", edgeId, isStart: ep === "start" }
		}

		const waypointEl = el.closest("[data-bpmnkit-waypoint]")
		if (waypointEl) {
			const id = waypointEl.getAttribute("data-bpmnkit-id")
			const wpIdxStr = waypointEl.getAttribute("data-bpmnkit-waypoint-idx")
			if (id && wpIdxStr !== null) {
				const wpIdx = Number(wpIdxStr)
				const rect = this._svg.getBoundingClientRect()
				const pt = screenToDiagram(clientX, clientY, this._viewport.state, rect)
				return { type: "edge-waypoint", id, wpIdx, pt }
			}
		}

		const edgeHitEl = el.closest("[data-bpmnkit-edge-hit]")
		if (edgeHitEl) {
			const rect = this._svg.getBoundingClientRect()
			const diag = screenToDiagram(clientX, clientY, this._viewport.state, rect)
			// Use geometry to find the nearest edge across all edges — DOM z-order
			// can cause elementFromPoint to return the wrong edge's hit area when
			// edges are close together.
			const seg = this._nearestEdgeSegment(diag)
			if (seg) {
				// A press near the segment midpoint inserts a waypoint; a press
				// elsewhere along the segment moves the whole segment.
				const midDist = Math.hypot(seg.projPt.x - seg.mid.x, seg.projPt.y - seg.mid.y)
				const nearMidpoint = midDist < 12 / this._viewport.state.scale
				return {
					type: "edge-segment",
					id: seg.edgeId,
					segIdx: seg.segIdx,
					isHoriz: seg.isHoriz,
					projPt: seg.projPt,
					nearMidpoint,
				}
			}
		}

		const shapeEl = el.closest("[data-bpmnkit-id]")
		if (shapeEl && (this._shapesG.contains(shapeEl) || this._containersG.contains(shapeEl))) {
			const id = shapeEl.getAttribute("data-bpmnkit-id")
			// A pool or lane is grabbed by its header; its body is canvas, for lasso and pan.
			if (id && this._swimlanes.has(id) && !this._onHeaderStrip(id, clientX, clientY)) {
				// Except as a connection's end: a black box has nothing inside, so its body is where a message lands.
				const end = this._connectSourceId() ? this._innermostShapeAt(clientX, clientY) : null
				return end ? { type: "shape", id: this._connectEnd(end) } : { type: "canvas" }
			}
			if (id) return { type: "shape", id: this._connectEnd(id) }
		}

		return { type: "canvas" }
	}

	/**
	 * While connecting, a partner's lane stands for its pool: a lane is no
	 * message end, and a partner's lanes cover all of its body but the name
	 * strip. An own lane stays itself, as a sequence flow is judged there.
	 */
	private _connectEnd(id: string): string {
		const defs = this._defs
		if (!defs || !this._connectSourceId() || !this._swimlanes.has(id)) return id
		const primary = primaryProcess(defs)
		const process = defs.processes.find(
			(p) => p !== primary && allLanes(p.laneSet).some((lane) => lane.id === id),
		)
		const pool = defs.collaborations
			.flatMap((c) => c.participants)
			.find((p) => process !== undefined && p.processRef === process.id)
		return pool?.id ?? id
	}

	/** The id of the smallest shape whose bounds hold the client point: the innermost lane, pool or node there. */
	private _innermostShapeAt(clientX: number, clientY: number): string | null {
		const rect = this._svg.getBoundingClientRect()
		const pt = screenToDiagram(clientX, clientY, this._viewport.state, rect)
		let best: RenderedShape | null = null
		for (const shape of this._shapes) {
			const b = shape.shape.bounds
			const inside = pt.x >= b.x && pt.x <= b.x + b.width && pt.y >= b.y && pt.y <= b.y + b.height
			const area = b.width * b.height
			const bestArea = best
				? best.shape.bounds.width * best.shape.bounds.height
				: Number.POSITIVE_INFINITY
			if (inside && area < bestArea) best = shape
		}
		return best?.id ?? null
	}

	/** Whether the client point lies on the name strip of pool or lane `id`: left, or top when vertical. */
	private _onHeaderStrip(id: string, clientX: number, clientY: number): boolean {
		const shape = this._shapeById.get(id)?.shape
		if (!shape) return false
		const rect = this._svg.getBoundingClientRect()
		const pt = screenToDiagram(clientX, clientY, this._viewport.state, rect)
		return shape.isHorizontal === false
			? pt.y - shape.bounds.y <= POOL_HEADER
			: pt.x - shape.bounds.x <= POOL_HEADER
	}

	/** Returns the nearest edge segment across all edges for the given diagram point. */
	private _nearestEdgeSegment(diag: DiagPoint): {
		edgeId: string
		segIdx: number
		isHoriz: boolean
		projPt: DiagPoint
		mid: DiagPoint
	} | null {
		let bestDist = Number.POSITIVE_INFINITY
		let bestEdgeId = ""
		let bestIdx = 0
		let bestProj: DiagPoint = { x: 0, y: 0 }
		let bestMid: DiagPoint = { x: 0, y: 0 }
		let bestHoriz = true
		let found = false

		for (const edge of this._edges) {
			const wps = edge.edge.waypoints
			for (let i = 0; i < wps.length - 1; i++) {
				const a = wps[i]
				const b = wps[i + 1]
				if (!a || !b) continue
				const dx = b.x - a.x
				const dy = b.y - a.y
				const lenSq = dx * dx + dy * dy
				let proj: DiagPoint
				if (lenSq < 0.001) {
					proj = { x: a.x, y: a.y }
				} else {
					const t = Math.max(0, Math.min(1, ((diag.x - a.x) * dx + (diag.y - a.y) * dy) / lenSq))
					proj = { x: a.x + t * dx, y: a.y + t * dy }
				}
				const dist = Math.hypot(diag.x - proj.x, diag.y - proj.y)
				if (dist < bestDist) {
					bestDist = dist
					bestEdgeId = edge.id
					bestIdx = i
					bestProj = proj
					bestMid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }
					bestHoriz = Math.abs(dy) <= Math.abs(dx)
					found = true
				}
			}
		}

		if (!found) return null
		return {
			edgeId: bestEdgeId,
			segIdx: bestIdx,
			isHoriz: bestHoriz,
			projPt: bestProj,
			mid: bestMid,
		}
	}

	/** Snaps a diagram point to nearby shape/waypoint positions and returns guide lines. */
	private _snapWaypoint(pt: DiagPoint): {
		pt: DiagPoint
		guides: Array<{ x1: number; y1: number; x2: number; y2: number }>
	} {
		const scale = this._viewport.state.scale
		const threshold = 8 / scale
		const EXT = 10000

		const xTargets: number[] = []
		const yTargets: number[] = []

		for (const shape of this._shapes) {
			const b = shape.shape.bounds
			xTargets.push(b.x, b.x + b.width / 2, b.x + b.width)
			yTargets.push(b.y, b.y + b.height / 2, b.y + b.height)
		}
		for (const edge of this._edges) {
			for (const wp of edge.edge.waypoints) {
				xTargets.push(wp.x)
				yTargets.push(wp.y)
			}
		}

		let snapX = pt.x
		let snapY = pt.y
		let minDx = threshold
		let minDy = threshold

		for (const tx of xTargets) {
			if (Math.abs(pt.x - tx) < minDx) {
				minDx = Math.abs(pt.x - tx)
				snapX = tx
			}
		}
		for (const ty of yTargets) {
			if (Math.abs(pt.y - ty) < minDy) {
				minDy = Math.abs(pt.y - ty)
				snapY = ty
			}
		}

		const guides: Array<{ x1: number; y1: number; x2: number; y2: number }> = []
		if (minDx < threshold) guides.push({ x1: snapX, y1: -EXT, x2: snapX, y2: EXT })
		if (minDy < threshold) guides.push({ x1: -EXT, y1: snapY, x2: EXT, y2: snapY })

		return { pt: { x: snapX, y: snapY }, guides }
	}

	// ── Theme + controls ──────────────────────────────────────────────

	private _applyTheme(theme: Theme): void {
		const resolved =
			theme === "auto"
				? window.matchMedia("(prefers-color-scheme: dark)").matches
					? "dark"
					: "light"
				: theme
		if (resolved === "light") {
			this._host.removeAttribute("data-theme")
		} else {
			this._host.setAttribute("data-theme", resolved)
		}
	}

	/** Finds the SVG group for a shape or edge by BPMN id. */
	private _elementById(id: string): SVGGElement | undefined {
		return this._shapeById.get(id)?.element ?? this._edgeById.get(id)?.element
	}

	/** Element bounding box in screen pixels relative to the host, or `null`. */
	private _absoluteBBox(id: string): ScreenBox | null {
		const box = this._boundsById(id)
		if (!box) return null
		const { tx, ty, scale } = this._viewport.state
		return {
			x: box.x * scale + tx,
			y: box.y * scale + ty,
			width: box.width * scale,
			height: box.height * scale,
		}
	}

	/** Diagram-coordinate bounds of a shape (from DI) or edge (waypoint bbox). */
	private _boundsById(id: string): { x: number; y: number; width: number; height: number } | null {
		const shape = this._shapeById.get(id)
		if (shape) {
			const { x, y, width, height } = shape.shape.bounds
			return { x, y, width, height }
		}
		const edge = this._edgeById.get(id)
		if (edge && edge.edge.waypoints.length > 0) {
			const xs = edge.edge.waypoints.map((w) => w.x)
			const ys = edge.edge.waypoints.map((w) => w.y)
			const minX = Math.min(...xs)
			const minY = Math.min(...ys)
			return { x: minX, y: minY, width: Math.max(...xs) - minX, height: Math.max(...ys) - minY }
		}
		return null
	}

	private _installPlugin(plugin: CanvasPlugin): void {
		this._plugins.push(plugin)
		const self = this
		const api: CanvasApi = {
			container: this._host,
			svg: this._svg,
			viewportEl: this._viewportG,
			getViewport: () => this._viewport.state,
			setViewport: (s) => this._viewport.set(s),
			getShapes: () => [...this._shapes],
			getEdges: () => [...this._edges],
			getTheme: () => this._theme,
			setTheme: (theme) => this.setTheme(theme),
			overlays: this._htmlOverlays,
			addMarker(id, cls) {
				self._elementById(id)?.classList.add(cls)
			},
			removeMarker(id, cls) {
				self._elementById(id)?.classList.remove(cls)
			},
			hasMarker(id, cls) {
				return self._elementById(id)?.classList.contains(cls) ?? false
			},
			toggleMarker(id, cls) {
				self._elementById(id)?.classList.toggle(cls)
			},
			zoom(scaleOrFit = "fit") {
				if (scaleOrFit === "fit") self.fitView()
				else self.setZoom(scaleOrFit)
			},
			viewbox() {
				const { tx, ty, scale } = self._viewport.state
				const { width, height } = self._svg.getBoundingClientRect()
				return {
					x: -tx / scale,
					y: -ty / scale,
					width: width / scale,
					height: height / scale,
					scale,
				}
			},
			scrollToElement(id) {
				self.scrollToElement(id)
			},
			// The editor works on one plane — the primary process's — and has no
			// drill-in. Saying so honestly is what lets a navigation plugin decline
			// to drill here, rather than appearing to and doing nothing.
			getPlanes() {
				const plane = self._defs ? primaryPlane(self._defs) : undefined
				return plane === undefined ? [] : [{ id: plane.bpmnElement, name: plane.bpmnElement }]
			},
			showPlane() {},
			getAbsoluteBBox(id) {
				return self._absoluteBBox(id)
			},
			on<K extends keyof CanvasEvents>(event: K, handler: CanvasEvents[K]) {
				return self.on(event as keyof EditorEvents, handler as EditorEvents[keyof EditorEvents])
			},
			emit<K extends keyof CanvasEvents>(event: K, ...args: Parameters<CanvasEvents[K]>) {
				self._emit(
					event as keyof EditorEvents,
					...(args as Parameters<EditorEvents[keyof EditorEvents]>),
				)
			},
		}
		plugin.install(api)
	}

	private _emit<K extends keyof EditorEvents>(
		event: K,
		...args: Parameters<EditorEvents[K]>
	): void {
		const handlers = this._listeners.get(event)
		if (!handlers) return
		for (const h of handlers) {
			;(h as (...a: typeof args) => void)(...args)
		}
	}
}

/** The `diagram:load` warnings of a render that is not a load. */
const NO_WARNINGS: ImportWarnings = { missingShapes: [], missingEdges: [] }

/**
 * Whether `defs` has flow nodes and draws none of them: a file written without
 * diagram interchange, which would otherwise open blank. An empty one has
 * nothing to lay out; its first edit draws the plane (`applyOp`).
 */
function drawsNoFlowNode(defs: BpmnDefinitions): boolean {
	const nodes = defs.processes.flatMap((p) => p.flowElements)
	if (nodes.length === 0) return false
	if (defs.diagrams.length === 0) return true
	const drawn = new Set(defs.diagrams.flatMap((d) => d.plane.shapes.map((s) => s.bpmnElement)))
	return !nodes.some((node) => drawn.has(node.id))
}
