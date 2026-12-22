import type { HistoryEntry } from "./reflector.js";

export interface WindowStats {
  iterations: number;
  accepted: number;
  /** Sum of accepted gains divided by iterations: improvement per iteration. */
  yieldPerIter: number;
}

export function windowStats(history: HistoryEntry[], from: number, to: number): WindowStats {
  const inWindow = history.filter((entry) => entry.kind === "patch" || entry.kind === "invalid").filter(
    (entry) => entry.iteration >= from && entry.iteration < to,
  );
  const accepted = inWindow.filter((entry) => entry.accepted);
  const gain = accepted.reduce((sum, entry) => sum + entry.delta, 0);
  return {
    iterations: inWindow.length,
    accepted: accepted.length,
    yieldPerIter: inWindow.length === 0 ? 0 : gain / inWindow.length,
  };
}

/** Frozen user message for the meta-reflector, which rewrites reflector.md. */
export function buildMetaPrompt(reflector: string, history: HistoryEntry[], stats: WindowStats): string {
  const lines = history
    .filter((entry) => entry.kind === "patch" || entry.kind === "invalid")
    .slice(-20)
    .map((entry) => `- iter ${entry.iteration} ${entry.accepted ? "ACCEPTED" : entry.kind === "invalid" ? "INVALID" : "rejected"} (Δ ${entry.delta.toFixed(3)}): ${entry.summary}${entry.reasons.length > 0 ? ` — ${entry.reasons.join("; ")}` : ""}`);
  return [
    "You improve the instructions of a *reflector*: a model that reads an AI coding agent's failed runs and proposes small patches to the agent's prompt, memory and skills. Each patch is kept only if it raises the agent's score on held-out tasks.",
    `# The reflector's current instructions (reflector.md)\n\`\`\`\n${reflector}\n\`\`\``,
    `# Its recent proposals\n${lines.join("\n") || "(none)"}`,
    `# Its yield over the last window: ${stats.accepted}/${stats.iterations} accepted, ${stats.yieldPerIter.toFixed(4)} score gained per iteration.`,
    "Look for patterns: invalid JSON, patches that overfit, repeated rejected ideas, patches too timid or too broad. Rewrite reflector.md so its proposals are accepted more often and gain more.",
    "The output format and path rules are given to the reflector separately and cannot be changed by you; focus on how it diagnoses failures and chooses changes.",
    'Reply with one JSON object in a ```json fenced block: {"summary": "...", "ops": [{"op": "write", "path": "reflector.md", "content": "..."}]}',
  ].join("\n\n");
}
