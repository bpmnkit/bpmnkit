export interface KeyActions {
	searchOpen(): boolean
	openSearch(): void
	closeSearch(): void
	hasSelect(): boolean
	clearSelect(): void
	up(): void
	fit(): void
	arrow(k: "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight"): void
}

export function bindKeys(root: HTMLElement, a: KeyActions): () => void {
	const onKey = (e: KeyboardEvent): void => {
		const t = e.target as HTMLElement | null
		const typing =
			t instanceof HTMLInputElement ||
			t instanceof HTMLSelectElement ||
			t instanceof HTMLTextAreaElement
		if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
			e.preventDefault()
			a.openSearch()
			return
		}
		if (e.key === "Escape") {
			if (a.searchOpen()) a.closeSearch()
			// Escape in some other field belongs to that field, not to the view.
			else if (typing) return
			else if (a.hasSelect()) a.clearSelect()
			else a.up()
			return
		}
		if (typing || e.metaKey || e.ctrlKey || e.altKey) return
		if (e.key === "/") {
			e.preventDefault()
			a.openSearch()
		} else if (e.key === "f") a.fit()
		else if (
			e.key === "ArrowUp" ||
			e.key === "ArrowDown" ||
			e.key === "ArrowLeft" ||
			e.key === "ArrowRight"
		) {
			e.preventDefault()
			a.arrow(e.key)
		}
	}
	root.addEventListener("keydown", onKey)
	return () => root.removeEventListener("keydown", onKey)
}
