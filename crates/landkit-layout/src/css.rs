//! `VIEW_CSS`: all colour and type of the view SVG (design §9). Every brand colour is
//! `var(--bpmnkit-*, #hex)`; status colours are semantic tokens with the same fallback form.

/// Styles for the classes of plan §2.7, including the viewer state classes.
pub const VIEW_CSS: &str = r#"
.lk-view{font-family:var(--bpmnkit-font,system-ui,-apple-system,sans-serif);font-size:12px;color:var(--bpmnkit-fg,#1a1a2e);--lk-card:var(--bpmnkit-accent,#1a56db);--lk-on:var(--bpmnkit-accent-fg,#ffffff)}
.lk-view text{fill:var(--lk-on)}
.lk-node:not(.lk-compound) text{text-anchor:middle}
.lk-node{cursor:pointer;transition:opacity 150ms}
.lk-node:focus{outline:none}
.lk-shape{fill:color-mix(in srgb,var(--lk-card) var(--lk-tone,100%),var(--bpmnkit-surface,#ffffff));stroke:color-mix(in srgb,var(--lk-card) 75%,var(--bpmnkit-fg,#1a1a2e));stroke-width:1}
.lk-kind-actor{--lk-card:var(--bpmnkit-teal,#0d9488)}
.lk-kind-secret{--lk-card:var(--bpmnkit-surface-2,#eeeef8);--lk-on:var(--bpmnkit-fg,#1a1a2e)}
.lk-kind-secret .lk-shape{stroke:var(--bpmnkit-accent,#1a56db)}
.lk-key{stroke:var(--bpmnkit-accent,#1a56db)}
.lk-external{--lk-card:color-mix(in srgb,var(--bpmnkit-fg-muted,#6666a0) 55%,var(--bpmnkit-surface,#ffffff));--lk-on:var(--bpmnkit-fg,#1a1a2e)}
.lk-glyph{fill:none;stroke:var(--lk-on);stroke-width:1.5}
.lk-eyebrow{font-family:var(--bpmnkit-font-mono,ui-monospace,monospace);font-size:10px;letter-spacing:.08em;opacity:.7}
.lk-title{font-size:15px;font-weight:600}
.lk-tech{font-family:var(--bpmnkit-font-mono,ui-monospace,monospace);font-size:11px;opacity:.8}
.lk-desc{font-size:12px;opacity:.85}
.lk-foot{font-family:var(--bpmnkit-font-mono,ui-monospace,monospace);font-size:10px;opacity:.7}
.lk-compound .lk-shape{fill:color-mix(in srgb,var(--bpmnkit-surface-2,#eeeef8) 60%,transparent);stroke:var(--bpmnkit-border,#d0d0e8)}
.lk-compound .lk-eyebrow,.lk-compound .lk-title{fill:var(--bpmnkit-fg-muted,#6666a0)}
.lk-compound .lk-title{font-family:var(--bpmnkit-font-mono,ui-monospace,monospace);font-size:12px;font-weight:600;text-transform:uppercase}
.lk-kind-group .lk-shape{stroke-dasharray:6 4}
.lk-kind-group:not(.lk-compound){--lk-card:var(--bpmnkit-surface-2,#eeeef8);--lk-on:var(--bpmnkit-fg,#1a1a2e)}
.lk-status-planned .lk-shape{fill:var(--bpmnkit-surface,#ffffff);stroke:var(--lk-card);stroke-width:1.5;stroke-dasharray:6 4}
.lk-status-planned{--lk-on:var(--bpmnkit-fg,#1a1a2e)}
.lk-status-deprecated .lk-shape{stroke:var(--bpmnkit-warn,#d97706);stroke-width:2}
.lk-status-retired{opacity:.4}
.lk-implicit .lk-shape{stroke-dasharray:2 3}
.lk-edge{transition:opacity 150ms}
.lk-edge-line{fill:none;stroke:var(--bpmnkit-fg-muted,#6666a0);stroke-width:1.5}
.lk-async .lk-edge-line{stroke-dasharray:6 4}
.lk-edge-hit{fill:none;stroke:transparent;stroke-width:12;cursor:pointer}
.lk-view marker path{fill:var(--bpmnkit-fg-muted,#6666a0)}
.lk-edge-label rect{fill:var(--bpmnkit-bg,#f4f4f8);stroke:var(--bpmnkit-border,#d0d0e8)}
.lk-edge-label text{font-family:var(--bpmnkit-font-mono,ui-monospace,monospace);font-size:12px;fill:var(--bpmnkit-fg,#1a1a2e);text-anchor:middle}
.lk-selected .lk-shape{stroke:var(--bpmnkit-accent,#1a56db);stroke-width:2;stroke-dasharray:6 3}
.lk-hover .lk-shape,.lk-edge.lk-hover .lk-edge-line{stroke:var(--bpmnkit-accent,#1a56db)}
.lk-dim{opacity:.25}
.lk-node:focus-visible .lk-shape{stroke:var(--bpmnkit-accent,#1a56db);stroke-width:3}
.lk-lens-hard .lk-shape{stroke:var(--bpmnkit-danger,#dc2626);stroke-width:2.5}
.lk-lens-soft .lk-shape{stroke:var(--bpmnkit-warn,#d97706);stroke-width:2;stroke-dasharray:4 3}
.lk-lens-step .lk-shape{stroke:var(--bpmnkit-teal,#0d9488);stroke-width:2.5}
.lk-lens-secret .lk-shape{stroke:var(--bpmnkit-accent,#1a56db);stroke-width:3}
.lk-lens-uses .lk-shape{stroke:var(--bpmnkit-danger,#dc2626);stroke-width:2.5}
.lk-lens-store .lk-shape{stroke:var(--bpmnkit-teal,#0d9488);stroke-width:2.5;stroke-dasharray:4 3}
.lk-external[class*="lk-lens-hue-"]{--lk-on:var(--bpmnkit-accent-fg,#ffffff)}
.lk-lens-hue-0{--lk-card:color-mix(in srgb,var(--bpmnkit-accent,#1a56db) 100%,transparent)}
.lk-lens-hue-1{--lk-card:var(--bpmnkit-teal,#0d9488)}
.lk-lens-hue-2{--lk-card:color-mix(in srgb,var(--bpmnkit-accent,#1a56db) 55%,var(--bpmnkit-teal,#0d9488))}
.lk-lens-hue-3{--lk-card:color-mix(in srgb,var(--bpmnkit-warn,#d97706) 70%,var(--bpmnkit-fg,#1a1a2e))}
.lk-lens-hue-4{--lk-card:color-mix(in srgb,var(--bpmnkit-accent,#1a56db) 60%,var(--bpmnkit-fg,#1a1a2e))}
.lk-lens-hue-5{--lk-card:color-mix(in srgb,var(--bpmnkit-teal,#0d9488) 60%,var(--bpmnkit-fg,#1a1a2e))}
.lk-lens-hue-6{--lk-card:color-mix(in srgb,var(--bpmnkit-success,#16a34a) 80%,var(--bpmnkit-fg,#1a1a2e))}
.lk-lens-hue-7{--lk-card:color-mix(in srgb,var(--bpmnkit-fg-muted,#6666a0) 80%,var(--bpmnkit-accent,#1a56db))}
@media (prefers-reduced-motion:reduce){.lk-node,.lk-edge{transition:none}}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_state_classes_and_reduced_motion() {
        for c in [
            "lk-selected",
            "lk-dim",
            "lk-hover",
            "lk-lens-hard",
            "lk-lens-soft",
            "lk-lens-step",
            "lk-lens-secret",
            "lk-lens-uses",
            "lk-lens-store",
        ] {
            assert!(VIEW_CSS.contains(&format!(".{c}")), "{c}");
        }
        for i in 0..8 {
            assert!(VIEW_CSS.contains(&format!(".lk-lens-hue-{i}")), "hue {i}");
        }
        assert!(VIEW_CSS.contains("prefers-reduced-motion"));
    }

    #[test]
    fn hex_only_as_var_fallback() {
        let b = VIEW_CSS.as_bytes();
        for (i, _) in VIEW_CSS.match_indices('#') {
            if !b.get(i + 1).is_some_and(|c| c.is_ascii_hexdigit()) {
                continue; // `#lk-arrow` id selector
            }
            let head = &VIEW_CSS[..i];
            let comma = head.rfind(',').expect("comma before hex");
            let open = head[..comma].rfind("var(--bpmnkit-");
            assert!(
                open.is_some_and(|o| !head[o..comma].contains(')')),
                "bare hex at {i}: {}",
                &VIEW_CSS[i.saturating_sub(40)..i + 8]
            );
        }
    }
}
