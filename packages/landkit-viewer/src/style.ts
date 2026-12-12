// Chrome styles (not the diagram: that is VIEW_CSS in Rust). `--bpmnkit-ds-*` rules: square corners,
// 1px hairlines, mono labels, one accent, no shadow / gradient / blur.
export const CHROME_CSS = `
body:has(.lkv){margin:0}
.lkv[data-theme="dark"]{--bpmnkit-ds-canvas:var(--bpmnkit-ds-dark-code,#0f1114);--bpmnkit-ds-surface:var(--bpmnkit-ds-dark,#14161a);--bpmnkit-ds-ink:var(--bpmnkit-ds-ink-on-dark,#f4f5f7);--bpmnkit-ds-ink-2:var(--bpmnkit-ds-ink-on-dark-2,#c8ccd2);--bpmnkit-ds-ink-3:var(--bpmnkit-ds-ink-muted,#9aa1aa);--bpmnkit-ds-ink-4:var(--bpmnkit-ds-ink-muted,#9aa1aa);--bpmnkit-ds-line:var(--bpmnkit-ds-line-dark,#2c3038);--bpmnkit-ds-line-soft:var(--bpmnkit-ds-line-dark,#2c3038);--bpmnkit-ds-line-strong:var(--bpmnkit-ds-ink-on-dark,#f4f5f7);--bpmnkit-ds-accent:var(--bpmnkit-ds-accent-on-dark,#c9755c);--bpmnkit-ds-accent-tint:var(--bpmnkit-ds-line-dark,#2c3038)}
/* Dark: cards mix toward the surface so white text keeps contrast on the lighter dark-theme hues. */
.lkv[data-theme="dark"] .lk-view{--lk-tone:58%}
.lkv{display:flex;flex-direction:column;height:100vh;min-height:360px;background:var(--bpmnkit-ds-canvas,#fbfbfc);color:var(--bpmnkit-ds-ink,#14161a);font-family:var(--bpmnkit-ds-font-sans,system-ui,sans-serif);font-size:14px}
.lkv *{box-sizing:border-box;border-radius:0}
.lkv-top,.lkv-foot{display:flex;align-items:center;gap:12px;padding:6px 12px;background:var(--bpmnkit-ds-surface,#fff);font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px}
.lkv-top{border-bottom:1px solid var(--bpmnkit-ds-line,#d8dbe0)}
.lkv-foot{border-top:1px solid var(--bpmnkit-ds-line,#d8dbe0);color:var(--bpmnkit-ds-ink-3,#5c6470);justify-content:space-between}
.lkv-crumbs{flex:1;display:flex;gap:6px;align-items:center;min-width:0;overflow:hidden;white-space:nowrap}
.lkv-crumbs button+button::before,.lkv-crumbs span+button::before{content:"/";margin-right:6px;color:var(--bpmnkit-ds-ink-4,#8b929c)}
.lkv-crumbs button,.lkv-link{all:unset;cursor:pointer;color:var(--bpmnkit-ds-ink-2,#4b5158);font:inherit}
.lkv-crumbs button[aria-current]{color:var(--bpmnkit-ds-ink,#14161a);font-weight:700}
.lkv-link{color:var(--bpmnkit-ds-accent,#a8503a);text-decoration:underline;text-underline-offset:2px;font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px}
.lkv-link[aria-current]{font-weight:700}
.lkv-searchbox{position:relative}
.lkv-search,.lkv-select,.lkv-btn{font:inherit;font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px;color:var(--bpmnkit-ds-ink,#14161a);background:var(--bpmnkit-ds-surface,#fff);border:1px solid var(--bpmnkit-ds-line,#d8dbe0);padding:4px 8px}
.lkv-btn{cursor:pointer}
.lkv-btn:hover,.lkv-select:hover{border-color:var(--bpmnkit-ds-line-strong,#14161a)}
.lkv-results{position:absolute;top:100%;left:0;right:0;z-index:5;margin:0;padding:0;list-style:none;background:var(--bpmnkit-ds-surface,#fff);border:1px solid var(--bpmnkit-ds-line-strong,#14161a);min-width:280px}
.lkv-results[hidden]{display:none}
.lkv-results li{padding:4px 8px;cursor:pointer;font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px;border-bottom:1px solid var(--bpmnkit-ds-line-soft,#e4e6ea)}
.lkv-results li[aria-selected="true"]{background:var(--bpmnkit-ds-accent-tint,#fdf3ef)}
.lkv-main{flex:1;display:flex;min-height:0}
.lkv-stage{position:relative;flex:1;overflow:hidden;cursor:grab;touch-action:none;background:var(--bpmnkit-ds-canvas,#fbfbfc)}
.lkv-canvas{position:absolute;left:0;top:0;transform-origin:0 0}
.lkv-canvas svg{display:block;max-width:none}
.lkv-tip{position:absolute;left:12px;bottom:12px;padding:4px 8px;background:var(--bpmnkit-ds-surface,#fff);border:1px solid var(--bpmnkit-ds-line,#d8dbe0);font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px;pointer-events:none}
.lkv-tip[hidden]{display:none}
.lkv-details{width:320px;flex:none;overflow:auto;padding:16px;border-left:1px solid var(--bpmnkit-ds-line,#d8dbe0);background:var(--bpmnkit-ds-surface,#fff)}
.lkv-details h2{margin:0 0 4px;font-size:18px;font-weight:600}
.lkv-details h3{margin:16px 0 4px;font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:11px;font-weight:400;letter-spacing:.08em;text-transform:uppercase;color:var(--bpmnkit-ds-ink-3,#5c6470);border-top:1px solid var(--bpmnkit-ds-line-soft,#e4e6ea);padding-top:8px}
.lkv-meta,.lkv-hint{margin:0;font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px;color:var(--bpmnkit-ds-ink-3,#5c6470)}
.lkv-stats{display:flex;flex-wrap:wrap;gap:0 6px}
.lkv-stats span{white-space:nowrap}
.lkv-stats span:not(:last-child)::after{content:" ·"}
.lkv-hint{margin-top:12px}
.lkv-desc{margin:8px 0}
.lkv-props{display:grid;grid-template-columns:auto 1fr;gap:2px 12px;margin:12px 0;font-size:12px}
.lkv-props dt{font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);color:var(--bpmnkit-ds-ink-3,#5c6470)}
.lkv-props dd{margin:0;word-break:break-word}
.lkv-list,.lkv-steps{margin:0;padding:0 0 0 16px;font-size:13px}
.lkv-list{list-style:none;padding:0}
.lkv-steps li{margin-bottom:6px}
.lkv-steps .lkv-meta{display:block;word-break:break-all}
.lkv-list li{padding:2px 0}
.lkv-cmd{display:flex;flex-wrap:wrap;gap:8px;align-items:center;justify-content:space-between}
.lkv-cmd code{font-family:var(--bpmnkit-ds-font-mono,ui-monospace,monospace);font-size:12px;overflow-wrap:anywhere}
.lkv :focus-visible,.lkv-canvas .lk-node:focus-visible .lk-shape{outline:2px dashed var(--bpmnkit-ds-accent,#a8503a);outline-offset:2px}
.lkv-canvas .lk-node:focus-visible{outline:none}
.lkv-canvas .lk-node:focus-visible .lk-shape{outline:none;stroke:var(--bpmnkit-accent,#1a56db);stroke-width:2;stroke-dasharray:6 3}
.lkv-stage.is-panning{cursor:grabbing}
@media (max-width:760px){.lkv-main{flex-direction:column}.lkv-details{width:auto;max-height:40%;border-left:0;border-top:1px solid var(--bpmnkit-ds-line,#d8dbe0)}}
@media (prefers-reduced-motion:reduce){.lkv *{transition:none!important}}
`
