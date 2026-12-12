// Own pan/zoom: ViewportController needs an SVG-internal <g>, but the views are standalone SVGs.
export interface Pan {
	fit(): void
	zoomBy(f: number): void
	state(): { tx: number; ty: number; scale: number }
	destroy(): void
}

const MIN = 0.1
const MAX = 6
// Small views fill more of the stage, but not so far that 12 px labels look like headings.
const FIT_MAX = 1.25

export function createPan(
	stage: HTMLElement,
	canvas: HTMLElement,
	size: () => { w: number; h: number },
): Pan {
	let tx = 0
	let ty = 0
	let scale = 1
	const apply = (): void => {
		canvas.style.transform = `translate(${tx}px,${ty}px) scale(${scale})`
	}
	const zoomAt = (f: number, cx: number, cy: number): void => {
		const next = Math.min(MAX, Math.max(MIN, scale * f))
		tx = cx - ((cx - tx) * next) / scale
		ty = cy - ((cy - ty) * next) / scale
		scale = next
		apply()
	}
	const rect = (): { w: number; h: number } => {
		const r = stage.getBoundingClientRect()
		return { w: r.width || 800, h: r.height || 600 }
	}
	const onWheel = (e: WheelEvent): void => {
		e.preventDefault()
		const r = stage.getBoundingClientRect()
		zoomAt(e.deltaY < 0 ? 1.1 : 1 / 1.1, e.clientX - r.left, e.clientY - r.top)
	}
	let drag: { x: number; y: number } | null = null
	let moved = 0
	const onDown = (e: PointerEvent): void => {
		if (e.button !== 0) return
		drag = { x: e.clientX, y: e.clientY }
		moved = 0
	}
	const onMove = (e: PointerEvent): void => {
		if (!drag) return
		const dx = e.clientX - drag.x
		const dy = e.clientY - drag.y
		moved += Math.abs(dx) + Math.abs(dy)
		drag = { x: e.clientX, y: e.clientY }
		if (moved > 4) {
			tx += dx
			ty += dy
			apply()
		}
	}
	const onUp = (): void => {
		drag = null
	}
	// A drag must not count as a click on the node it ended over.
	const onClick = (e: MouseEvent): void => {
		if (moved > 4) {
			e.stopPropagation()
			e.preventDefault()
		}
		moved = 0
	}
	stage.addEventListener("wheel", onWheel, { passive: false })
	stage.addEventListener("pointerdown", onDown)
	window.addEventListener("pointermove", onMove)
	window.addEventListener("pointerup", onUp)
	window.addEventListener("pointercancel", onUp)
	stage.addEventListener("click", onClick, true)
	return {
		fit() {
			const { w, h } = size()
			const r = rect()
			scale = Math.min(MAX, Math.max(MIN, Math.min((r.w - 96) / w, (r.h - 96) / h, FIT_MAX)))
			tx = (r.w - w * scale) / 2
			ty = (r.h - h * scale) / 2
			apply()
		},
		zoomBy(f) {
			const r = rect()
			zoomAt(f, r.w / 2, r.h / 2)
		},
		state: () => ({ tx, ty, scale }),
		destroy() {
			stage.removeEventListener("wheel", onWheel)
			stage.removeEventListener("pointerdown", onDown)
			window.removeEventListener("pointermove", onMove)
			window.removeEventListener("pointerup", onUp)
			window.removeEventListener("pointercancel", onUp)
			stage.removeEventListener("click", onClick, true)
		},
	}
}
