import type { HistoryEntry } from "./reflector.js";

export interface Point {
  iteration: number;
  val: number;
  accepted: boolean;
  totalUsd: number;
  /** Size of the agent-facing genome. */
  chars: number;
}

export interface Summary {
  seedVal: number;
  bestVal: number;
  seedTest: number;
  bestTest: number;
  versions: number;
  /** Agent patches the gate kept (excludes prunes and reflector changes). */
  keptPatches: number;
  totalUsd: number;
}

const escape = (text: string): string =>
  text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");

function chart(points: Point[]): string {
  const width = 720;
  const height = 260;
  const pad = { left: 44, right: 16, top: 16, bottom: 32 };
  const maxIter = Math.max(1, ...points.map((point) => point.iteration));
  const x = (iteration: number): number => pad.left + (iteration / maxIter) * (width - pad.left - pad.right);
  const y = (value: number): number => pad.top + (1 - value) * (height - pad.top - pad.bottom);
  const path = points.map((point, index) => `${index === 0 ? "M" : "L"}${x(point.iteration).toFixed(1)},${y(point.val).toFixed(1)}`).join(" ");
  const grid = [0, 0.25, 0.5, 0.75, 1]
    .map((tick) => `<line x1="${pad.left}" x2="${width - pad.right}" y1="${y(tick)}" y2="${y(tick)}" class="grid"/><text x="${pad.left - 8}" y="${y(tick) + 4}" text-anchor="end">${Math.round(tick * 100)}%</text>`)
    .join("");
  const marks = points
    .filter((point) => point.accepted)
    .map((point) => `<circle cx="${x(point.iteration)}" cy="${y(point.val)}" r="4"><title>iter ${point.iteration}: ${(point.val * 100).toFixed(1)}%</title></circle>`)
    .join("");
  return `<svg viewBox="0 0 ${width} ${height}" role="img" aria-label="Validation pass rate by iteration">${grid}<path d="${path}" class="line"/>${marks}<text x="${width / 2}" y="${height - 6}" text-anchor="middle">iteration</text></svg>`;
}

export function renderReport(points: Point[], history: HistoryEntry[], summary: Summary): string {
  const pct = (value: number): string => `${(value * 100).toFixed(1)}%`;
  const rows = history
    .map((entry) => `<tr class="${entry.accepted ? "ok" : ""}"><td>${entry.iteration}</td><td>${entry.kind}</td><td>${entry.accepted ? "kept" : "rejected"}</td><td>${entry.delta >= 0 ? "+" : ""}${entry.delta.toFixed(3)}</td><td>${escape(entry.summary)}${entry.reasons.length > 0 ? `<div class="why">${escape(entry.reasons.join("; "))}</div>` : ""}</td></tr>`)
    .join("");
  return `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>Evolve report</title>
<style>
:root{color-scheme:light dark;--fg:#1f2328;--muted:#656d76;--line:#0969da;--bg:#fff;--grid:#d0d7de;--ok:#dafbe1}
@media (prefers-color-scheme:dark){:root{--fg:#e6edf3;--muted:#8d96a0;--line:#4493f8;--bg:#0d1117;--grid:#30363d;--ok:#12261e}}
body{font:15px/1.5 system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;color:var(--fg);background:var(--bg)}
.tiles{display:grid;grid-template-columns:repeat(4,1fr);gap:12px;margin:1rem 0}.tile{border:1px solid var(--grid);border-radius:8px;padding:10px}
.tile b{display:block;font-size:22px}.tile span{color:var(--muted);font-size:13px}
svg{width:100%;height:auto}svg text{fill:var(--muted);font-size:11px}.grid{stroke:var(--grid)}.line{fill:none;stroke:var(--line);stroke-width:2}circle{fill:var(--line)}
table{border-collapse:collapse;width:100%;font-size:13px}td,th{text-align:left;padding:4px 6px;border-bottom:1px solid var(--grid);vertical-align:top}tr.ok{background:var(--ok)}.why{color:var(--muted)}
</style></head><body>
<h1>Evolve report</h1>
<div class="tiles">
<div class="tile"><span>Validation</span><b>${pct(summary.seedVal)} → ${pct(summary.bestVal)}</b></div>
<div class="tile"><span>Held-out test</span><b>${pct(summary.seedTest)} → ${pct(summary.bestTest)}</b></div>
<div class="tile"><span>Patches kept</span><b>${summary.keptPatches}</b></div>
<div class="tile"><span>Spend</span><b>$${summary.totalUsd.toFixed(2)}</b></div>
</div>
<h2>Best validation pass rate</h2>
${chart(points)}
<h2>History</h2>
<table><thead><tr><th>Iter</th><th>Kind</th><th>Outcome</th><th>Δ val</th><th>Change</th></tr></thead><tbody>${rows}</tbody></table>
</body></html>
`;
}
